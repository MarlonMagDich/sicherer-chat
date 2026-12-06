//! Device session: everything one device holds (account, device, inbox key, MLS state,
//! groups) behind a byte-oriented API. `wasm` only marshals this to JS; native tests use it
//! directly. The whole state exports to one blob for the encrypted local store.

use std::collections::BTreeMap;

use openmls::prelude::{HashType, OpenMlsCrypto as _, OpenMlsProvider as _};
use openmls_traits::signatures::Signer as _;

use tls_codec::{
    DeserializeBytes, Serialize as _, TlsDeserializeBytes, TlsSerialize, TlsSize, VLBytes,
};
use zeroize::Zeroizing;

use crate::anbieter::{Anbieter, SUITE_ID, VERSION};
use crate::fehler::{Ergebnis, Fehler};
use crate::gruppe::{Ausgang, Gruppe};
use crate::gruppeninfo::{self, Gruppeninfo};
use crate::identitaet::{Geraet, Konto, KontoIdentitaet};
use crate::nachricht::{self, Empfangen};
use crate::postfach;
use crate::schluesselpakete;
use crate::sicherheitsnummer::{self, Sicherheitsnummer};
use crate::umschlag::{self, Art, Postfachausweis, Postfachschluessel};

/// ML-DSA context string of server proofs (server `konto::MLDSA_KONTEXT`).
pub const SERVER_KONTEXT: &[u8] = b"sicherer-chat/server/v1";

#[derive(TlsSerialize, TlsDeserializeBytes, TlsSize)]
struct Abbild {
    version: u8,
    konto: VLBytes,
    geraet: VLBytes,
    postfach: VLBytes,
    anbieter: VLBytes,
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

    pub fn exportieren(&self) -> Ergebnis<Zeroizing<Vec<u8>>> {
        let a = Abbild {
            version: VERSION,
            konto: self.konto.exportieren()?.to_vec().into(),
            geraet: self.geraet.exportieren()?.to_vec().into(),
            postfach: self.postfach.exportieren()?.to_vec().into(),
            anbieter: self.anbieter.exportieren()?.to_vec().into(),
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
        let g = Gruppe::beitreten(&self.anbieter, welcome)?;
        let id = g.id().to_vec();
        self.gruppen.insert(id.clone(), g);
        Ok(id)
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

    pub fn bestaetigt(&mut self, id: &[u8]) -> Ergebnis<()> {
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

    pub fn empfangen(&mut self, id: &[u8], bytes: &[u8]) -> Ergebnis<Empfangen> {
        let a = &self.anbieter;
        let gr = self
            .gruppen
            .get_mut(id)
            .ok_or(Fehler::Regel("unknown group"))?;
        nachricht::empfangen(gr, a, bytes)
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

    /// Creates a real group named `name` with this account as the only admin.
    pub fn gruppe_erstellen_mit_name(&mut self, name: &str) -> Ergebnis<Vec<u8>> {
        let a = &self.anbieter;
        let info = Gruppeninfo {
            name: name.into(),
            admins: vec![gruppeninfo::konto_hash(
                a,
                &self.geraet.nachweis().inhalt.konto,
            )?],
        };
        let g = Gruppe::erstellen_mit_info(a, &self.geraet, &info)?;
        let id = g.id().to_vec();
        self.gruppen.insert(id.clone(), g);
        Ok(id)
    }

    /// Name of a real group; `None` for a 1:1 chat.
    pub fn gruppenname(&mut self, id: &[u8]) -> Ergebnis<Option<String>> {
        Ok(self.gruppe(id)?.info()?.map(|i| i.name))
    }

    /// Sets name and admin accounts (given as leaf indices of their devices). Pending.
    pub fn info_setzen(
        &mut self,
        id: &[u8],
        name: &str,
        admin_leaves: &[u32],
    ) -> Ergebnis<Ausgang> {
        let (a, g) = (&self.anbieter, &self.geraet);
        let gr = self
            .gruppen
            .get_mut(id)
            .ok_or(Fehler::Regel("unknown group"))?;
        let mut admins = Vec::new();
        for (i, n) in gr.mitglieder()? {
            if admin_leaves.contains(&i) {
                let h = gruppeninfo::konto_hash(a, &n.inhalt.konto)?;
                if !admins.contains(&h) {
                    admins.push(h);
                }
            }
        }
        gr.info_setzen(
            a,
            g,
            &Gruppeninfo {
                name: name.into(),
                admins,
            },
        )
    }

    pub fn verlassen(&mut self, id: &[u8]) -> Ergebnis<Vec<Vec<u8>>> {
        let (a, g) = (&self.anbieter, &self.geraet);
        let gr = self
            .gruppen
            .get_mut(id)
            .ok_or(Fehler::Regel("unknown group"))?;
        gr.verlassen(a, g)
    }

    pub fn vorschlaege_festschreiben(&mut self, id: &[u8]) -> Ergebnis<Option<Ausgang>> {
        let (a, g) = (&self.anbieter, &self.geraet);
        let gr = self
            .gruppen
            .get_mut(id)
            .ok_or(Fehler::Regel("unknown group"))?;
        gr.vorschlaege_festschreiben(a, g)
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

    pub fn oeffnen(&self, bytes: &[u8]) -> Ergebnis<(Art, Vec<u8>)> {
        umschlag::oeffnen(&self.anbieter, &self.postfach, bytes)
    }

    /// Keys the server checks for this device: device Ed25519 (MLS leaf key) and account
    /// ML-DSA-65 (server `konto.rs`).
    pub fn serverschluessel(&self) -> (Vec<u8>, Vec<u8>) {
        (
            self.geraet
                .nachweis()
                .inhalt
                .geraet_ed25519
                .as_slice()
                .to_vec(),
            self.konto.identitaet().mldsa65.as_slice().to_vec(),
        )
    }

    /// Hybrid signature over a server message: Ed25519 by the device key, ML-DSA-65 by the
    /// account key with context [`SERVER_KONTEXT`]. Only the two fixed, domain-separated
    /// message forms below are signed, so the leaf key is no general-purpose oracle.
    fn server_signieren(&self, nachricht: &[u8]) -> Ergebnis<(Vec<u8>, Vec<u8>)> {
        let ed = self
            .geraet
            .sign(nachricht)
            .map_err(|_| Fehler::Regel("ed25519 sign"))?;
        Ok((ed, self.konto.mldsa_signieren(SERVER_KONTEXT, nachricht)?))
    }

    /// Registration proof: `"sicherer-chat/konto/v1\0" ‖ challenge ‖ inbox ‖
    /// SHA-256(credential) ‖ name`.
    pub fn registrierung_signieren(
        &self,
        herausforderung: &[u8; 32],
        postfach: &[u8; 32],
        credential: &[u8],
    ) -> Ergebnis<(Vec<u8>, Vec<u8>)> {
        let h = self
            .anbieter
            .crypto()
            .hash(HashType::Sha2_256, credential)
            .map_err(|_| Fehler::Regel("sha-256"))?;
        let n = [
            b"sicherer-chat/konto/v1\0".as_slice(),
            herausforderung,
            postfach,
            &h,
            self.benutzername().as_bytes(),
        ]
        .concat();
        self.server_signieren(&n)
    }

    /// Proof of a newly linked device (server `geraete.rs`): `"sicherer-chat/geraet/v1\0" ‖
    /// challenge ‖ inbox ‖ SHA-256(credential) ‖ ticket`.
    pub fn geraet_signieren(
        &self,
        herausforderung: &[u8; 32],
        postfach: &[u8; 32],
        credential: &[u8],
        ticket: &[u8; 32],
    ) -> Ergebnis<(Vec<u8>, Vec<u8>)> {
        let h = self
            .anbieter
            .crypto()
            .hash(HashType::Sha2_256, credential)
            .map_err(|_| Fehler::Regel("sha-256"))?;
        let n = [
            b"sicherer-chat/geraet/v1\0".as_slice(),
            herausforderung,
            postfach,
            &h,
            ticket,
        ]
        .concat();
        self.server_signieren(&n)
    }

    /// Login proof: `"sicherer-chat/anmeldung/v1\0" ‖ challenge`.
    pub fn anmeldung_signieren(&self, herausforderung: &[u8; 32]) -> Ergebnis<(Vec<u8>, Vec<u8>)> {
        self.server_signieren(
            &[b"sicherer-chat/anmeldung/v1\0".as_slice(), herausforderung].concat(),
        )
    }

    /// Safety number with the account `fremd` (TLS identity).
    pub fn sicherheitsnummer(&self, fremd: &[u8]) -> Ergebnis<Sicherheitsnummer> {
        let f = KontoIdentitaet::tls_deserialize_exact_bytes(fremd)?;
        sicherheitsnummer::berechnen(&self.konto.identitaet(), &f)
    }
}

/// Self-test for the start page: two sessions, Welcome in an envelope, messages both ways,
/// Update commit, equal mailboxes and safety numbers, state export/import.
pub fn selbsttest() -> Ergebnis<String> {
    let mut a = Sitzung::neu("alice")?;
    let mut b = Sitzung::neu("bob")?;
    let id = a.gruppe_erstellen()?;
    let paket = b.schluesselpakete(1)?.remove(0);
    let aus = a.hinzufuegen(&id, &[&paket])?;
    a.bestaetigt(&id)?;
    let welcome = aus.welcome.ok_or(Fehler::Regel("no welcome"))?;
    let u = a.verschliessen(
        &b.postfachausweis()?,
        &b.identitaet()?,
        Art::Welcome,
        &welcome,
    )?;
    let (_, w) = b.oeffnen(&u)?;
    b.beitreten(&w)?;
    let m = a.senden(&id, "Hallo Bob".as_bytes())?;
    let erwartet = |e: Empfangen, t: &[u8]| match e {
        Empfangen::Nachricht { daten, .. } if daten == t => Ok(()),
        _ => Err(Fehler::Regel("self-test message")),
    };
    erwartet(b.empfangen(&id, &m)?, b"Hallo Bob")?;
    let up = b.aktualisieren(&id)?;
    b.bestaetigt(&id)?;
    a.empfangen(&id, &up.commit)?;
    let mut b = Sitzung::importieren(&b.exportieren()?)?;
    let m = b.senden(&id, "Hallo Alice".as_bytes())?;
    erwartet(a.empfangen(&id, &m)?, b"Hallo Alice")?;
    if a.postfach(&id)?.id != b.postfach(&id)?.id
        || a.sicherheitsnummer(&b.identitaet()?)? != b.sicherheitsnummer(&a.identitaet()?)?
    {
        return Err(Fehler::Regel("self-test mailbox or safety number"));
    }
    Ok(format!(
        "ok: suite 0x{SUITE_ID:04X}, epoch {}, 2 members, envelope, safety number",
        a.epoche(&id)?
    ))
}
