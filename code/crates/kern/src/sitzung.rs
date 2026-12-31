//! Device session: everything one device holds (account, device, inbox key, MLS state,
//! groups) behind a byte-oriented API. `wasm` only marshals this to JS; native tests use it
//! directly. The whole state exports to one blob for the encrypted local store.

use std::collections::BTreeMap;

use tls_codec::{
    DeserializeBytes, SecretVLBytes, Serialize as _, TlsDeserializeBytes, TlsSerialize, TlsSize,
    VLBytes,
};
use zeroize::Zeroizing;

use crate::anbieter::{Anbieter, VERSION};
use crate::fehler::{Ergebnis, Fehler};
use crate::gruppe::{Ausgang, Gruppe, Kontowechsel};
use crate::gruppeninfo;
use crate::identitaet::{Geraet, Konto, KontoIdentitaet};
use crate::nachricht::{self, Empfangen};
use crate::postfach;
use crate::schluesselpakete;
use crate::sicherheitsnummer::{self, Sicherheitsnummer};
use crate::umschlag::{self, Art, Postfachausweis, Postfachschluessel};

/// ML-DSA context string of server proofs (server `konto::MLDSA_KONTEXT`).
pub const SERVER_KONTEXT: &[u8] = b"sicherer-chat/server/v1";

mod echte_gruppen;
mod selbsttest;
mod server;
pub use selbsttest::selbsttest;

#[derive(TlsSerialize, TlsDeserializeBytes, TlsSize)]
struct Abbild {
    version: u8,
    konto: SecretVLBytes,
    geraet: SecretVLBytes,
    postfach: SecretVLBytes,
    anbieter: SecretVLBytes,
    gruppen: Vec<VLBytes>,
}

/// Mailbox of a group as handed to the client (token for depositing, hash for the server).
pub struct PostfachDaten {
    pub epoche: u64,
    pub id: [u8; 32],
    pub token: Zeroizing<[u8; 32]>,
    pub token_hash: [u8; 32],
}

/// Member of a group as shown in the UI.
pub struct Mitglied {
    pub index: u32,
    pub benutzername: String,
    pub geraet_id: [u8; 16],
    /// Device Ed25519 key (MLS leaf signature key) from the co-signed credential.
    pub geraet_schluessel: Vec<u8>,
    pub identitaet: Vec<u8>,
    /// Admin of a real group (always false in 1:1 chats and key-package info).
    pub admin: bool,
}

/// All crypto state of one device.
pub struct Sitzung {
    anbieter: Anbieter,
    konto: Konto,
    geraet: Geraet,
    postfach: Postfachschluessel,
    gruppen: BTreeMap<Vec<u8>, Gruppe>,
}

impl Sitzung {
    /// New account with its first device and inbox key.
    pub fn neu(name: &str) -> Ergebnis<Self> {
        let anbieter = Anbieter::neu()?;
        let konto = Konto::neu(name)?;
        let geraet = Geraet::neu(&konto)?;
        let postfach = Postfachschluessel::neu(&anbieter)?;
        Ok(Self {
            anbieter,
            konto,
            geraet,
            postfach,
            gruppen: BTreeMap::new(),
        })
    }

    /// Session of a newly linked device (see `kopplung.rs`): no groups yet.
    pub(crate) fn aus_teilen(
        anbieter: Anbieter,
        konto: Konto,
        geraet: Geraet,
        postfach: Postfachschluessel,
    ) -> Self {
        Self {
            anbieter,
            konto,
            geraet,
            postfach,
            gruppen: BTreeMap::new(),
        }
    }

    /// Existing device: answers the linking QR `code` of a new device (co-signed credential,
    /// account identity and the sync snapshot `daten`, sealed to the code's key).
    pub fn kopplung_verschliessen(&self, code: &[u8], daten: &[u8]) -> Ergebnis<Vec<u8>> {
        crate::kopplung::verschliessen(&self.anbieter, &self.konto, code, daten)
    }

    /// Seals a report (BA-14 JSON) to the operator's X-Wing report key (envelope art 4).
    pub fn meldung_verschliessen(&self, betreiber: &[u8], nutzlast: &[u8]) -> Ergebnis<Vec<u8>> {
        crate::umschlag::meldung_verschliessen(&self.anbieter, betreiber, nutzlast)
    }

    pub fn exportieren(&self) -> Ergebnis<Zeroizing<Vec<u8>>> {
        let a = Abbild {
            version: VERSION,
            konto: self.konto.exportieren()?.as_slice().into(),
            geraet: self.geraet.exportieren()?.as_slice().into(),
            postfach: self.postfach.exportieren()?.as_slice().into(),
            anbieter: self.anbieter.exportieren()?.as_slice().into(),
            gruppen: self.gruppen.keys().map(|k| k.clone().into()).collect(),
        };
        Ok(Zeroizing::new(a.tls_serialize_detached()?))
    }

    pub fn importieren(bytes: &[u8]) -> Ergebnis<Self> {
        let a = Abbild::tls_deserialize_exact_bytes(bytes)?;
        if a.version != VERSION {
            return Err(Fehler::Version(a.version));
        }
        let anbieter = Anbieter::importieren(a.anbieter.as_slice())?;
        let mut gruppen = BTreeMap::new();
        for id in a.gruppen {
            let g = Gruppe::laden(&anbieter, id.as_slice())?
                .ok_or(Fehler::Regel("group missing in state"))?;
            gruppen.insert(id.into(), g);
        }
        Ok(Self {
            konto: Konto::importieren(a.konto.as_slice())?,
            geraet: Geraet::importieren(a.geraet.as_slice())?,
            postfach: Postfachschluessel::importieren(a.postfach.as_slice())?,
            anbieter,
            gruppen,
        })
    }

    pub fn benutzername(&self) -> &str {
        self.konto.name()
    }

    pub fn geraet_id(&self) -> [u8; 16] {
        self.geraet.id()
    }

    /// Signs a remote wipe command for the own device `geraet` (`loeschbefehl.rs`).
    pub fn loeschbefehl_erstellen(&self, geraet: &[u8; 16], zeit: u64) -> Ergebnis<Vec<u8>> {
        crate::loeschbefehl::erstellen(&self.konto, geraet, zeit)
    }

    /// Verifies a remote wipe command for this device of this account; returns its time.
    pub fn loeschbefehl_pruefen(&self, befehl: &[u8]) -> Ergebnis<u64> {
        crate::loeschbefehl::pruefen(&self.konto.identitaet(), &self.geraet.id(), befehl)
    }

    /// TLS-encoded account identity (Ed25519 + ML-DSA-65 public keys).
    pub fn identitaet(&self) -> Ergebnis<Vec<u8>> {
        Ok(self.konto.identitaet().tls_serialize_detached()?)
    }

    /// TLS-encoded, account-signed inbox key for the key directory.
    pub fn postfachausweis(&self) -> Ergebnis<Vec<u8>> {
        let a = self.postfach.ausweis(&self.konto, self.geraet.id())?;
        Ok(a.tls_serialize_detached()?)
    }

    pub fn schluesselpakete(&self, anzahl: usize) -> Ergebnis<Vec<Vec<u8>>> {
        schluesselpakete::erzeugen(&self.anbieter, &self.geraet, anzahl)
    }

    pub fn letzte_zuflucht(&self) -> Ergebnis<Vec<u8>> {
        schluesselpakete::letzte_zuflucht(&self.anbieter, &self.geraet)
    }

    fn gruppe(&mut self, id: &[u8]) -> Ergebnis<&mut Gruppe> {
        self.gruppen
            .get_mut(id)
            .ok_or(Fehler::Regel("unknown group"))
    }

    pub fn gruppen(&self) -> Vec<Vec<u8>> {
        self.gruppen.keys().cloned().collect()
    }

    pub fn gruppe_erstellen(&mut self) -> Ergebnis<Vec<u8>> {
        let g = Gruppe::erstellen(&self.anbieter, &self.geraet)?;
        let id = g.id().to_vec();
        self.gruppen.insert(id.clone(), g);
        Ok(id)
    }

    pub fn beitreten(&mut self, welcome: &[u8]) -> Ergebnis<Vec<u8>> {
        Ok(self.beitreten_mit_absender(welcome)?.0)
    }

    /// Joins; returns the group id and the leaf index of the member who sent the Welcome.
    pub fn beitreten_mit_absender(&mut self, welcome: &[u8]) -> Ergebnis<(Vec<u8>, u32)> {
        let (g, absender) = Gruppe::beitreten_mit_absender(&self.anbieter, welcome)?;
        let id = g.id().to_vec();
        self.gruppen.insert(id.clone(), g);
        Ok((id, absender))
    }

    /// Forgets a group: all its MLS state leaves the provider storage.
    pub fn gruppe_loeschen(&mut self, id: &[u8]) -> Ergebnis<()> {
        let g = self
            .gruppen
            .remove(id)
            .ok_or(Fehler::Regel("unknown group"))?;
        g.loeschen(&self.anbieter)
    }

    /// Validates a contact's key package; returns its verified device credential's username,
    /// device id and account identity (TLS), as for group members.
    pub fn paket_info(&self, paket: &[u8]) -> Ergebnis<Mitglied> {
        let p = schluesselpakete::pruefen(&self.anbieter, paket)?;
        let n = p.nachweis;
        Ok(Mitglied {
            index: 0,
            benutzername: String::from_utf8_lossy(n.inhalt.benutzername()).into(),
            geraet_id: n.inhalt.geraet_id,
            geraet_schluessel: n.inhalt.geraet_ed25519.as_slice().to_vec(),
            identitaet: n.inhalt.konto.tls_serialize_detached()?,
            admin: false,
        })
    }

    pub fn hinzufuegen(&mut self, id: &[u8], pakete: &[&[u8]]) -> Ergebnis<Ausgang> {
        let (a, g) = (&self.anbieter, &self.geraet);
        let gr = self
            .gruppen
            .get_mut(id)
            .ok_or(Fehler::Regel("unknown group"))?;
        gr.hinzufuegen(a, g, pakete)
    }

    pub fn entfernen(&mut self, id: &[u8], leaves: &[u32]) -> Ergebnis<Ausgang> {
        let (a, g) = (&self.anbieter, &self.geraet);
        let gr = self
            .gruppen
            .get_mut(id)
            .ok_or(Fehler::Regel("unknown group"))?;
        gr.entfernen(a, g, leaves)
    }

    pub fn aktualisieren(&mut self, id: &[u8]) -> Ergebnis<Ausgang> {
        let (a, g) = (&self.anbieter, &self.geraet);
        let gr = self
            .gruppen
            .get_mut(id)
            .ok_or(Fehler::Regel("unknown group"))?;
        gr.aktualisieren(a, g)
    }

    pub fn bestaetigt(&mut self, id: &[u8]) -> Ergebnis<Kontowechsel> {
        let a = &self.anbieter;
        let gr = self
            .gruppen
            .get_mut(id)
            .ok_or(Fehler::Regel("unknown group"))?;
        gr.bestaetigt(a)
    }

    pub fn verworfen(&mut self, id: &[u8]) -> Ergebnis<()> {
        let a = &self.anbieter;
        let gr = self
            .gruppen
            .get_mut(id)
            .ok_or(Fehler::Regel("unknown group"))?;
        gr.verworfen(a)
    }

    pub fn senden(&mut self, id: &[u8], daten: &[u8]) -> Ergebnis<Vec<u8>> {
        let (a, g) = (&self.anbieter, &self.geraet);
        let gr = self
            .gruppen
            .get_mut(id)
            .ok_or(Fehler::Regel("unknown group"))?;
        nachricht::senden(gr, a, g, daten)
    }

    pub fn empfangen(&mut self, id: &[u8], bytes: &[u8], ist_commit: bool) -> Ergebnis<Empfangen> {
        let a = &self.anbieter;
        let gr = self
            .gruppen
            .get_mut(id)
            .ok_or(Fehler::Regel("unknown group"))?;
        nachricht::empfangen(gr, a, bytes, ist_commit)
    }

    pub fn epoche(&mut self, id: &[u8]) -> Ergebnis<u64> {
        Ok(self.gruppe(id)?.epoche())
    }

    pub fn mitglieder(&mut self, id: &[u8]) -> Ergebnis<Vec<Mitglied>> {
        let a = &self.anbieter;
        let gr = self.gruppen.get(id).ok_or(Fehler::Regel("unknown group"))?;
        let info = gr.info()?;
        gr.mitglieder()?
            .into_iter()
            .map(|(index, n)| {
                let admin = match &info {
                    Some(i) => i.ist_admin(&gruppeninfo::konto_hash(a, &n.inhalt.konto)?),
                    None => false,
                };
                Ok(Mitglied {
                    index,
                    benutzername: String::from_utf8_lossy(n.inhalt.benutzername()).into(),
                    geraet_id: n.inhalt.geraet_id,
                    geraet_schluessel: n.inhalt.geraet_ed25519.as_slice().to_vec(),
                    identitaet: n.inhalt.konto.tls_serialize_detached()?,
                    admin,
                })
            })
            .collect()
    }

    pub fn postfach(&mut self, id: &[u8]) -> Ergebnis<PostfachDaten> {
        let a = &self.anbieter;
        let gr = self.gruppen.get(id).ok_or(Fehler::Regel("unknown group"))?;
        let p = postfach::ableiten(gr, a)?;
        Ok(PostfachDaten {
            token_hash: postfach::token_hash(a, &p.token)?,
            epoche: p.epoche,
            id: p.id,
            token: p.token,
        })
    }

    /// Seals `nutzlast` to a contact's device; the inbox key must be signed by `identitaet`.
    pub fn verschliessen(
        &self,
        ausweis: &[u8],
        identitaet: &[u8],
        art: Art,
        nutzlast: &[u8],
    ) -> Ergebnis<Vec<u8>> {
        let id = KontoIdentitaet::tls_deserialize_exact_bytes(identitaet)?;
        let aw = Postfachausweis::tls_deserialize_exact_bytes(ausweis)?;
        umschlag::verschliessen(&self.anbieter, aw.pruefen(&id)?, art, nutzlast)
    }

    /// MLS device id from an inbox certificate of one of this account's devices (server device
    /// list, BA-09); the certificate must be signed by this account.
    pub fn ausweis_geraet(&self, ausweis: &[u8]) -> Ergebnis<[u8; 16]> {
        let aw = Postfachausweis::tls_deserialize_exact_bytes(ausweis)?;
        aw.pruefen(&self.konto.identitaet())?;
        Ok(aw.inhalt.geraet_id)
    }

    /// True when the inbox certificate `ausweis` (from the server directory entry of a name) is
    /// signed by the account `identitaet`: binds a self-asserted username to that account
    /// (BA-13 PA2-02).
    pub fn ausweis_von(&self, ausweis: &[u8], identitaet: &[u8]) -> bool {
        let Ok(id) = KontoIdentitaet::tls_deserialize_exact_bytes(identitaet) else {
            return false;
        };
        Postfachausweis::tls_deserialize_exact_bytes(ausweis)
            .is_ok_and(|aw| aw.pruefen(&id).is_ok())
    }

    pub fn oeffnen(&self, bytes: &[u8]) -> Ergebnis<(Art, Vec<u8>)> {
        match umschlag::oeffnen(&self.anbieter, &self.postfach, bytes)? {
            (Art::Meldung, _) => Err(Fehler::Format("report in a device inbox")),
            o => Ok(o),
        }
    }

    /// Safety number with the account `fremd` (TLS identity).
    pub fn sicherheitsnummer(&self, fremd: &[u8]) -> Ergebnis<Sicherheitsnummer> {
        let f = KontoIdentitaet::tls_deserialize_exact_bytes(fremd)?;
        sicherheitsnummer::berechnen(&self.konto.identitaet(), &f)
    }
}
