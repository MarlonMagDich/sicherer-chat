//! Account flows (port of `web/src/lib/konto.ts` and `schluessel.ts`): register, unlock, lock,
//! delete, invites, settings, own devices, key package top-up.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use crate::sperre::Sperrzeit;

/// Store record name of the crypto state export.
pub const KERN: &str = "kern";
/// Store record name of [`Kontodaten`].
pub const KONTO: &str = "konto";

/// Account data of this device (record `konto`, encrypted with the store).
#[derive(Clone, Serialize, Deserialize)]
pub struct Kontodaten {
    pub v: u8,
    pub name: String,
    /// Device inbox token (base64url); the server only knows its SHA-256.
    pub postfach_token: Zeroizing<String>,
    #[serde(default)]
    pub einstellungen: Einstellungen,
    /// Codes of invites created on this device, by server id.
    #[serde(default)]
    pub einladungen: BTreeMap<String, Zeroizing<String>>,
    /// Muted chats and groups (synced to the own devices, R-33).
    #[serde(default)]
    pub stumm: BTreeSet<String>,
    /// Global „Lesebestätigungen“ switch off (default on; synced, AE-23, `quittungen.rs`).
    #[serde(default)]
    pub quittungen_aus: bool,
    /// Per-chat overrides of the switch (synced).
    #[serde(default)]
    pub quittungen_chats: BTreeMap<String, bool>,
}

impl Kontodaten {
    /// Overwrites tokens and invite codes.
    pub fn wischen(&mut self) {
        self.postfach_token.zeroize();
        for c in self.einladungen.values_mut() {
            c.zeroize();
        }
        self.einladungen.clear();
    }
}

/// Settings of this device.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct Einstellungen {
    #[serde(default)]
    pub sperrzeit: Sperrzeit,
    /// Tutorial after registration still to show.
    #[serde(default)]
    pub einfuehrung_offen: bool,
    /// Self-destruct default (synced to the own devices, BA-19).
    #[serde(default)]
    pub selbstloeschen: crate::selbstloeschen::Regel,
}

use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::api::{Api, NeuesGeraet, aus_b64, b64, feld};
use crate::entsperren::Huellen;
use crate::fehler::{Ergebnis, KlientFehler};
use crate::netz::Methode;
use crate::sitzung::Serversitzung;
use crate::sperre::Entsperrt;
use crate::tresor::{self, Speicherschluessel, Tresor};

/// Key packages kept on the server per device, refilled below [`NACHFUELLEN_UNTER`].
pub const ZIEL: usize = 100;
pub const NACHFUELLEN_UNTER: usize = 20;

/// Writes the crypto state and the account data in one transaction (after every change).
pub fn speichern(e: &mut Entsperrt) -> Ergebnis<()> {
    speichern_mit(e, |_| Ok(()))
}

/// Like [`speichern`], with the writes of `dazu` in the same transaction: what follows from the
/// new crypto state (group lines) is never missing after a crash.
pub fn speichern_mit(
    e: &mut Entsperrt,
    dazu: impl FnOnce(&crate::tresor::Tresor) -> Ergebnis<()>,
) -> Ergebnis<()> {
    let zustand = e.kern.exportieren()?;
    let daten = &e.daten;
    e.tresor.transaktion(|t| {
        t.schreiben(KERN, &zustand)?;
        t.schreiben_json(KONTO, daten)?;
        dazu(t)
    })
}

/// Crypto state and account data as last stored; `None` before the first save.
pub fn gespeichert(
    t: &crate::tresor::Tresor,
) -> Ergebnis<Option<(kern::sitzung::Sitzung, Kontodaten)>> {
    let (Some(zustand), Some(daten)) = (t.lesen(KERN)?, t.lesen_json(KONTO)?) else {
        return Ok(None);
    };
    Ok(Some((
        kern::sitzung::Sitzung::importieren(&zustand)?,
        daten,
    )))
}

/// Puts core and account data back to the stored state after a rollback that failed, and allows
/// writes again. Only between two runs: no chat of the failed run may still be in memory.
pub fn wiederherstellen(e: &mut Entsperrt) -> Ergebnis<()> {
    if !e.tresor.ist_blockiert() {
        return Ok(());
    }
    let Some((kern, daten)) = gespeichert(&e.tresor)? else {
        return e.tresor.frei();
    };
    e.kern = kern;
    e.daten = daten;
    e.tresor.blockieren(false);
    Ok(())
}

/// New device keys for the server: random inbox token, its hash as public inbox address.
pub struct Geraetedaten {
    pub token: Zeroizing<[u8; 32]>,
    pub postfach: [u8; 32],
    pub credential: Vec<u8>,
}

impl Geraetedaten {
    pub fn neu(kern: &kern::sitzung::Sitzung) -> Ergebnis<Self> {
        use sha2::Digest;
        let mut token = Zeroizing::new([0u8; 32]);
        getrandom::fill(token.as_mut()).map_err(|_| KlientFehler::intern("zufall"))?;
        let postfach: [u8; 32] = sha2::Sha256::digest(token.as_ref()).into();
        Ok(Self {
            token,
            postfach,
            credential: kern.postfachausweis()?,
        })
    }

    /// Device record with the server proof `signatur`.
    pub fn geraet(
        &self,
        kern: &kern::sitzung::Sitzung,
        signatur: (Vec<u8>, Vec<u8>),
    ) -> NeuesGeraet {
        let (ed25519, mldsa) = kern.serverschluessel();
        NeuesGeraet {
            ed25519,
            mldsa,
            credential: self.credential.clone(),
            postfach: self.postfach,
            signatur,
        }
    }
}

/// Sets up the local store for a device the server accepted (registration or pairing):
/// random store key, passphrase wrapper, crypto state and account data.
pub fn einrichten(
    verzeichnis: &Path,
    kern: kern::sitzung::Sitzung,
    daten: Kontodaten,
    passphrase: &str,
    sitzung: String,
    argon2: (u32, u32),
) -> Ergebnis<Entsperrt> {
    let schluessel = Speicherschluessel::neu()?;
    crate::entsperren::loeschen(verzeichnis, None)?;
    let tresor = Tresor::anlegen(verzeichnis, &schluessel)?;
    let mut huellen = Huellen::neu(verzeichnis)?.mit_argon2(argon2.0, argon2.1);
    huellen.passphrase_setzen(&schluessel, passphrase)?;
    let mut server = Serversitzung::default();
    server.setzen(sitzung);
    let mut e = Entsperrt {
        tresor,
        schluessel,
        kern,
        daten,
        server,
        fernloeschen: false,
    };
    speichern(&mut e)?;
    Ok(e)
}

/// Opens the store with an unwrapped store key and loads crypto state and account data.
pub fn oeffnen(verzeichnis: &Path, schluessel: Speicherschluessel) -> Ergebnis<Entsperrt> {
    let tresor = Tresor::oeffnen(verzeichnis, &schluessel)?;
    let unvollstaendig = || KlientFehler::Intern {
        text: "Die gespeicherten Daten sind unvollständig.".to_owned(),
    };
    let zustand = tresor.lesen(KERN)?.ok_or_else(unvollstaendig)?;
    let daten: Kontodaten = tresor.lesen_json(KONTO)?.ok_or_else(unvollstaendig)?;
    let kern = kern::sitzung::Sitzung::importieren(&zustand)?;
    Ok(Entsperrt {
        tresor,
        schluessel,
        kern,
        daten,
        server: Serversitzung::default(),
        fernloeschen: false,
    })
}

/// Registration (port of `konto.ts` `registrieren`): fresh identity, server registration with
/// the invite, then the local store. Nothing is stored locally if the server refuses.
pub async fn registrieren(
    api: &Api,
    verzeichnis: &Path,
    name: &str,
    einladung: &str,
    passphrase: &str,
    argon2: (u32, u32),
    attest: Option<Arc<dyn crate::kopplung::Attestierung>>,
) -> Ergebnis<Entsperrt> {
    if !crate::passphrase::name_gueltig(name) {
        return Err(KlientFehler::eingabe(
            "Der Benutzername muss 3 bis 32 Zeichen haben: Kleinbuchstaben, Ziffern, Punkt oder Unterstrich.",
        ));
    }
    crate::passphrase::pruefen(passphrase)?;
    let kern = kern::sitzung::Sitzung::neu(name)?;
    let g = Geraetedaten::neu(&kern)?;
    let h = api.herausforderung().await?;
    let nachricht = kern.registrierung_nachricht(&h, &g.postfach, &g.credential)?;
    let attest = crate::kopplung::attestierung(attest, &nachricht).await?;
    let signatur = kern.registrierung_signieren(&h, &g.postfach, &g.credential)?;
    let sitzung = api
        .registrieren(
            name,
            einladung.trim(),
            &h,
            &g.geraet(&kern, signatur),
            attest,
        )
        .await?;
    let daten = Kontodaten {
        v: 1,
        name: name.to_owned(),
        postfach_token: Zeroizing::new(b64(g.token.as_ref())),
        einstellungen: Einstellungen {
            einfuehrung_offen: true,
            ..Einstellungen::default()
        },
        einladungen: BTreeMap::new(),
        stumm: BTreeSet::new(),
        quittungen_aus: false,
        quittungen_chats: BTreeMap::new(),
    };
    let verzeichnis = verzeichnis.to_owned();
    let passphrase = Zeroizing::new(passphrase.to_owned());
    tokio::task::spawn_blocking(move || {
        einrichten(&verzeichnis, kern, daten, &passphrase, sitzung, argon2)
    })
    .await
    .map_err(|_| KlientFehler::intern("join"))?
}

/// Keeps [`ZIEL`] key packages and one last-resort package on the server (port of
/// `schluessel.ts`). The state is saved before the upload: a crash in between leaves unused
/// private keys, never uploaded packages without keys. Returns the number uploaded.
pub async fn schluessel_auffuellen(api: &Api, e: &mut Entsperrt) -> Ergebnis<usize> {
    let s = api
        .mit(e, Methode::Get, "/api/schluesselpakete", None)
        .await?;
    let anzahl = s
        .get("schluesselpakete")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let reserve = s.get("reserve").and_then(Value::as_bool).unwrap_or(false);
    if anzahl >= NACHFUELLEN_UNTER && reserve {
        return Ok(0);
    }
    let neu = if anzahl < NACHFUELLEN_UNTER {
        ZIEL - anzahl
    } else {
        0
    };
    let pakete = if neu > 0 {
        e.kern.schluesselpakete(neu)?
    } else {
        Vec::new()
    };
    let letzte = if reserve {
        None
    } else {
        Some(e.kern.letzte_zuflucht()?)
    };
    speichern(e)?;
    let mut body = json!({ "pakete": pakete.iter().map(|p| b64(p)).collect::<Vec<_>>() });
    if let Some(r) = letzte {
        body["reserve"] = json!(b64(&r));
    }
    api.mit(e, Methode::Post, "/api/schluesselpakete", Some(&body))
        .await?;
    Ok(pakete.len())
}

/// Invite created on this device.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Einladung {
    pub id: String,
    /// Known only on the device that created it.
    pub code: Option<String>,
    /// Day of expiry (days since the Unix epoch); 0 if unknown.
    pub ablauf_tag: i64,
}

/// Open invites of the account and the limit.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Einladungen {
    pub max: u32,
    pub einladungen: Vec<Einladung>,
}

/// Creates an invite and keeps its code locally (the server only knows its hash).
pub async fn einladung_erstellen(api: &Api, e: &mut Entsperrt) -> Ergebnis<Einladung> {
    let v = api.mit(e, Methode::Post, "/api/einladungen", None).await?;
    let id = feld(&v, "id")?.to_owned();
    let code = feld(&v, "code")?.to_owned();
    e.daten
        .einladungen
        .insert(id.clone(), Zeroizing::new(code.clone()));
    speichern(e)?;
    Ok(Einladung {
        id,
        code: Some(code),
        ablauf_tag: 0,
    })
}

/// Open invites with the codes known here; forgets codes of used invites.
pub async fn einladungen(api: &Api, e: &mut Entsperrt) -> Ergebnis<Einladungen> {
    let v = api.mit(e, Methode::Get, "/api/einladungen", None).await?;
    let max = v.get("max").and_then(Value::as_u64).unwrap_or(0) as u32;
    let mut liste = Vec::new();
    for x in v
        .get("einladungen")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let id = feld(x, "id")?.to_owned();
        let ablauf_tag = x.get("ablauf_tag").and_then(Value::as_i64).unwrap_or(0);
        liste.push(Einladung {
            code: e.daten.einladungen.get(&id).map(|c| c.to_string()),
            id,
            ablauf_tag,
        });
    }
    let vorher = e.daten.einladungen.len();
    e.daten
        .einladungen
        .retain(|id, _| liste.iter().any(|x| &x.id == id));
    if e.daten.einladungen.len() != vorher {
        speichern(e)?;
    }
    Ok(Einladungen {
        max,
        einladungen: liste,
    })
}

pub async fn einladung_zurueckziehen(api: &Api, e: &mut Entsperrt, id: &str) -> Ergebnis<()> {
    let pfad = format!("/api/einladungen/{}", url_teil(id));
    api.mit(e, Methode::Delete, &pfad, None).await?;
    e.daten.einladungen.remove(id);
    speichern(e)
}

/// Percent-encodes a path segment (ids, codes, names are ASCII; anything else is escaped).
pub fn url_teil(s: &str) -> String {
    let mut aus = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            aus.push(char::from(b));
        } else {
            aus.push_str(&format!("%{b:02X}"));
        }
    }
    aus
}

/// Deletes the account on the server; the caller then locks and wipes the device.
pub async fn loeschen(api: &Api, e: &mut Entsperrt) -> Ergebnis<()> {
    api.mit(e, Methode::Delete, "/api/konto", None).await?;
    e.server.wischen();
    Ok(())
}

/// Removes store and wrappers from the device.
pub fn lokal_loeschen(
    verzeichnis: &Path,
    plattform: Option<&std::sync::Arc<dyn crate::entsperren::Plattformschluessel>>,
) -> Ergebnis<()> {
    tresor::loeschen(verzeichnis)?;
    crate::entsperren::loeschen(verzeichnis, plattform)
}

/// Device inbox token (relay `abholen` on the own device inbox).
pub fn postfach_token(e: &Entsperrt) -> Ergebnis<Zeroizing<Vec<u8>>> {
    Ok(Zeroizing::new(aus_b64(&e.daten.postfach_token)?))
}
