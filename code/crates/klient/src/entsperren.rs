//! Unlock factors (AE-03, B-28): the random store key (`tresor.rs`) is wrapped once per factor.
//! Each wrapper alone opens the store; removing one leaves the others working.
//!
//! - Passphrase (reserve, exactly one): KEK = Argon2id(NFKC(passphrase), salt16) with the
//!   parameters of `kern::passwort` (64 MiB, t = 3).
//! - Platform key (one per device): random KEK, wrapped by the platform (Secure Enclave /
//!   StrongBox behind biometrics) through [`Plattformschluessel`]; the core sees only an opaque
//!   blob.
//! - Passkey / security key via WebAuthn PRF (several per device): KEK = HKDF-SHA256(PRF output,
//!   salt = wrapper id, info = "sicherer-chat/passkey-prf/v1"). All passkeys of the store are
//!   evaluated with the same random 32-byte PRF input, so one assertion over all allowed
//!   credentials suffices; the answering credential id selects the wrapper.
//!
//! Store key under KEK: AES-256-GCM, fresh 12-byte nonce, associated data
//! `"sicherer-chat/huelle/v1\0" ‖ art ‖ 0 ‖ id` (wrappers cannot be swapped). The wrappers live in
//! `huellen.json` next to the store: salts, ids, ciphertexts – nothing usable without a factor.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use zeroize::{Zeroize, Zeroizing};

use crate::fehler::{Ergebnis, KlientFehler};
use crate::tresor::Speicherschluessel;

/// File name of the wrapper list.
pub const DATEI: &str = "huellen.json";
const AAD: &[u8] = b"sicherer-chat/huelle/v1\0";
const PRF_INFO: &[u8] = b"sicherer-chat/passkey-prf/v1";

/// Error of a platform callback (Swift/Kotlin).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum PlattformFehler {
    /// The user cancelled (biometric prompt, passkey sheet).
    Abgebrochen,
    /// Key gone (biometrics changed, passkey deleted) or the platform failed.
    Fehlgeschlagen { grund: String },
}

impl std::fmt::Display for PlattformFehler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Abgebrochen => f.write_str("abgebrochen"),
            Self::Fehlgeschlagen { grund } => write!(f, "fehlgeschlagen: {grund}"),
        }
    }
}

impl std::error::Error for PlattformFehler {}

impl From<uniffi::UnexpectedUniFFICallbackError> for PlattformFehler {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Fehlgeschlagen { grund: e.reason }
    }
}

/// Device-bound key behind biometrics (iOS Secure Enclave, Android StrongBox/TEE). Called from
/// a background thread; may block while the biometric prompt is shown.
#[uniffi::export(with_foreign)]
pub trait Plattformschluessel: Send + Sync {
    /// Wraps `daten` (32 bytes) with the device key; creates the key on first use.
    fn verpacken(&self, daten: Vec<u8>) -> Result<Vec<u8>, PlattformFehler>;
    /// Unwraps after biometric confirmation.
    fn entpacken(&self, verpackt: Vec<u8>) -> Result<Vec<u8>, PlattformFehler>;
    /// Deletes the device key (wrapper removed or store deleted).
    fn loeschen(&self);
}

/// Result of a passkey ceremony with the PRF extension.
#[derive(uniffi::Record)]
pub struct PasskeyAntwort {
    /// Credential id of the passkey that answered.
    pub credential_id: Vec<u8>,
    /// 32-byte PRF output for the given input.
    pub prf: Vec<u8>,
}

/// Passkeys / security keys with the WebAuthn PRF extension (rp „chat.marlonmagdich.de“).
#[uniffi::export(with_foreign)]
pub trait Passkeys: Send + Sync {
    /// Creates a new passkey and evaluates PRF with `eingabe` (follow-up assertion if the
    /// authenticator does not return PRF at registration).
    fn anlegen(&self, eingabe: Vec<u8>) -> Result<PasskeyAntwort, PlattformFehler>;
    /// Assertion limited to `erlaubt` credential ids, PRF evaluated with `eingabe`.
    fn pruefen(
        &self,
        erlaubt: Vec<Vec<u8>>,
        eingabe: Vec<u8>,
    ) -> Result<PasskeyAntwort, PlattformFehler>;
}

/// Kind of unlock factor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum Entsperrart {
    Passphrase,
    Plattform,
    Passkey,
    /// Emergency passphrase (BA-19, AE-09): opens an empty view and wipes this device.
    Notfall,
}

impl Entsperrart {
    fn kennung(self) -> &'static [u8] {
        match self {
            Self::Passphrase => b"passphrase",
            Self::Plattform => b"plattform",
            Self::Passkey => b"passkey",
            Self::Notfall => b"notfall",
        }
    }
}

/// Unlock factor as listed in the settings (no secret).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Entsperrweg {
    pub id: String,
    pub art: Entsperrart,
    /// Label chosen by the user (passkeys), else empty.
    pub name: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Huelle {
    id: String,
    art: Entsperrart,
    /// nonce(12) ‖ AES-256-GCM(store key).
    verpackt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    salz: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    speicher_kib: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    durchlaeufe: Option<u32>,
    /// Platform-wrapped KEK (opaque).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plattform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    credential_id: Option<String>,
    #[serde(default)]
    name: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Datei {
    v: u8,
    /// PRF input shared by all passkeys of this store.
    prf_eingabe: String,
    huellen: Vec<Huelle>,
}

/// The wrappers of one store.
pub struct Huellen {
    pfad: PathBuf,
    datei: Datei,
    argon2: (u32, u32),
}

fn zufall<const N: usize>() -> Ergebnis<[u8; N]> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).map_err(|_| KlientFehler::intern("zufall"))?;
    Ok(b)
}

fn aus_b64(s: &str) -> Ergebnis<Vec<u8>> {
    B64.decode(s).map_err(|_| KlientFehler::intern("huellen"))
}

fn aad(art: Entsperrart, id: &str) -> Vec<u8> {
    [AAD, art.kennung(), &[0], id.as_bytes()].concat()
}

fn verpacken(
    kek: &[u8; 32],
    art: Entsperrart,
    id: &str,
    s: &Speicherschluessel,
) -> Ergebnis<String> {
    let nonce = zufall::<12>()?;
    let ct = Aes256Gcm::new(kek.into())
        .encrypt(
            &Nonce::from(nonce),
            Payload {
                msg: s.bytes(),
                aad: &aad(art, id),
            },
        )
        .map_err(|_| KlientFehler::intern("aead"))?;
    Ok(B64.encode([nonce.as_slice(), &ct].concat()))
}

fn entpacken(kek: &[u8; 32], h: &Huelle) -> Option<Speicherschluessel> {
    let roh = aus_b64(&h.verpackt).ok()?;
    if roh.len() < 12 + 16 {
        return None;
    }
    let (nonce, ct) = roh.split_at(12);
    let klar = Zeroizing::new(
        Aes256Gcm::new(kek.into())
            .decrypt(
                &Nonce::try_from(nonce).ok()?,
                Payload {
                    msg: ct,
                    aad: &aad(h.art, &h.id),
                },
            )
            .ok()?,
    );
    Speicherschluessel::aus_bytes(&klar).ok()
}

fn passphrase_kek(passphrase: &str, salz: &[u8], m: u32, t: u32) -> Ergebnis<Zeroizing<[u8; 32]>> {
    let mut p: String = passphrase.nfkc().collect();
    let r = kern::passwort::argon2id(p.as_bytes(), salz, m, t);
    p.zeroize();
    Ok(r?)
}

fn prf_kek(prf: &[u8], id: &str) -> Ergebnis<Zeroizing<[u8; 32]>> {
    if prf.len() != 32 {
        return Err(KlientFehler::entsperren(
            "Der Sicherheitsschlüssel hat keine gültige Antwort geliefert.",
        ));
    }
    let mut kek = Zeroizing::new([0u8; 32]);
    hkdf::Hkdf::<sha2::Sha256>::new(Some(id.as_bytes()), prf)
        .expand(PRF_INFO, kek.as_mut())
        .map_err(|_| KlientFehler::intern("hkdf"))?;
    Ok(kek)
}

fn plattform_fehler(e: PlattformFehler) -> KlientFehler {
    match e {
        PlattformFehler::Abgebrochen => KlientFehler::entsperren("Entsperren abgebrochen."),
        PlattformFehler::Fehlgeschlagen { .. } => KlientFehler::entsperren(
            "Entsperren mit diesem Gerät ist fehlgeschlagen. Bitte nutze deine Passphrase.",
        ),
    }
}

fn falsche_passphrase() -> KlientFehler {
    KlientFehler::entsperren("Die Passphrase ist falsch.")
}

/// Path of the wrapper file in `verzeichnis`.
pub fn pfad(verzeichnis: &Path) -> PathBuf {
    verzeichnis.join(DATEI)
}

impl Huellen {
    /// Empty wrapper list for a new store (written with the first wrapper).
    pub fn neu(verzeichnis: &Path) -> Ergebnis<Self> {
        Ok(Self {
            pfad: pfad(verzeichnis),
            datei: Datei {
                v: 1,
                prf_eingabe: B64.encode(zufall::<32>()?),
                huellen: Vec::new(),
            },
            argon2: kern::passwort::STANDARD,
        })
    }

    /// Loads the wrappers; `None` if this device has no store.
    pub fn laden(verzeichnis: &Path) -> Ergebnis<Option<Self>> {
        let p = pfad(verzeichnis);
        let bytes = match std::fs::read(&p) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(KlientFehler::intern("huellen lesen")),
        };
        let datei: Datei =
            serde_json::from_slice(&bytes).map_err(|_| KlientFehler::intern("huellen"))?;
        if datei.v != 1 {
            return Err(KlientFehler::intern("huellen version"));
        }
        Ok(Some(Self {
            pfad: p,
            datei,
            argon2: kern::passwort::STANDARD,
        }))
    }

    /// Argon2id parameters for new passphrase wrappers (tests use the minimum).
    pub fn mit_argon2(mut self, speicher_kib: u32, durchlaeufe: u32) -> Self {
        self.argon2 = (speicher_kib, durchlaeufe);
        self
    }

    /// Writes atomically (temp file + fsync + rename + directory fsync): a power loss leaves
    /// either the old or the new file, never a truncated one.
    fn sichern(&self) -> Ergebnis<()> {
        let bytes = serde_json::to_vec(&self.datei).map_err(|_| KlientFehler::intern("json"))?;
        atomar_schreiben(&self.pfad, &bytes)
    }

    /// Unlock factors for the settings.
    pub fn wege(&self) -> Vec<Entsperrweg> {
        self.datei
            .huellen
            .iter()
            .map(|h| Entsperrweg {
                id: h.id.clone(),
                art: h.art,
                name: h.name.clone(),
            })
            .collect()
    }

    pub fn hat(&self, art: Entsperrart) -> bool {
        self.datei.huellen.iter().any(|h| h.art == art)
    }

    fn neue_id() -> Ergebnis<String> {
        Ok(B64.encode(zufall::<16>()?))
    }

    fn ersetzen(&mut self, art: Entsperrart, h: Huelle) -> Ergebnis<()> {
        self.datei.huellen.retain(|x| x.art != art);
        self.datei.huellen.push(h);
        self.sichern()
    }

    /// Sets (or replaces) the passphrase wrapper.
    pub fn passphrase_setzen(&mut self, s: &Speicherschluessel, passphrase: &str) -> Ergebnis<()> {
        self.passphrase_art_setzen(s, passphrase, Entsperrart::Passphrase)
    }

    /// Sets (or replaces) the emergency passphrase wrapper. It wraps the same store key, so the
    /// wipe can still log in once to remove this device on the server.
    pub fn notfall_setzen(&mut self, s: &Speicherschluessel, passphrase: &str) -> Ergebnis<()> {
        self.passphrase_art_setzen(s, passphrase, Entsperrart::Notfall)
    }

    fn passphrase_art_setzen(
        &mut self,
        s: &Speicherschluessel,
        passphrase: &str,
        art: Entsperrart,
    ) -> Ergebnis<()> {
        let id = Self::neue_id()?;
        let salz = zufall::<16>()?;
        let (m, t) = self.argon2;
        let kek = passphrase_kek(passphrase, &salz, m, t)?;
        let h = Huelle {
            verpackt: verpacken(&kek, art, &id, s)?,
            id,
            art,
            salz: Some(B64.encode(salz)),
            speicher_kib: Some(m),
            durchlaeufe: Some(t),
            plattform: None,
            credential_id: None,
            name: String::new(),
        };
        self.ersetzen(art, h)
    }

    /// Sets (or replaces) this device's platform-key wrapper.
    pub fn plattform_setzen(
        &mut self,
        s: &Speicherschluessel,
        p: &dyn Plattformschluessel,
    ) -> Ergebnis<()> {
        let id = Self::neue_id()?;
        let kek = Zeroizing::new(zufall::<32>()?);
        let blob = p.verpacken(kek.to_vec()).map_err(plattform_fehler)?;
        let h = Huelle {
            verpackt: verpacken(&kek, Entsperrart::Plattform, &id, s)?,
            id,
            art: Entsperrart::Plattform,
            salz: None,
            speicher_kib: None,
            durchlaeufe: None,
            plattform: Some(B64.encode(blob)),
            credential_id: None,
            name: String::new(),
        };
        self.ersetzen(Entsperrart::Plattform, h)
    }

    /// Adds a passkey wrapper (a passkey already registered here is replaced).
    pub fn passkey_hinzufuegen(
        &mut self,
        s: &Speicherschluessel,
        p: &dyn Passkeys,
        name: &str,
    ) -> Ergebnis<String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 40 {
            return Err(KlientFehler::eingabe(
                "Der Name muss 1 bis 40 Zeichen haben.",
            ));
        }
        let mut a = p
            .anlegen(aus_b64(&self.datei.prf_eingabe)?)
            .map_err(plattform_fehler)?;
        let id = Self::neue_id()?;
        let kek = prf_kek(&a.prf, &id);
        a.prf.zeroize();
        let kek = kek?;
        let cid = B64.encode(&a.credential_id);
        let h = Huelle {
            verpackt: verpacken(&kek, Entsperrart::Passkey, &id, s)?,
            id: id.clone(),
            art: Entsperrart::Passkey,
            salz: None,
            speicher_kib: None,
            durchlaeufe: None,
            plattform: None,
            credential_id: Some(cid.clone()),
            name: name.to_owned(),
        };
        self.datei
            .huellen
            .retain(|x| x.credential_id.as_deref() != Some(&cid));
        self.datei.huellen.push(h);
        self.sichern()?;
        Ok(id)
    }

    /// Removes a wrapper. The passphrase wrapper stays (reserve factor); it can only be changed.
    pub fn entfernen(&mut self, id: &str, p: Option<&dyn Plattformschluessel>) -> Ergebnis<()> {
        let Some(i) = self.datei.huellen.iter().position(|h| h.id == id) else {
            return Err(KlientFehler::eingabe("Diesen Entsperrweg gibt es nicht."));
        };
        let art = self.datei.huellen[i].art;
        if art == Entsperrart::Passphrase {
            return Err(KlientFehler::eingabe(
                "Die Passphrase bleibt als Reserve immer erhalten. Du kannst sie nur ändern.",
            ));
        }
        self.datei.huellen.remove(i);
        self.sichern()?;
        if art == Entsperrart::Plattform
            && let Some(p) = p
        {
            p.loeschen();
        }
        Ok(())
    }

    /// Store key from the passphrase.
    pub fn mit_passphrase(&self, passphrase: &str) -> Ergebnis<Speicherschluessel> {
        self.mit_art(passphrase, Entsperrart::Passphrase)
    }

    fn mit_art(&self, passphrase: &str, art: Entsperrart) -> Ergebnis<Speicherschluessel> {
        let h = self
            .datei
            .huellen
            .iter()
            .find(|h| h.art == art)
            .ok_or_else(falsche_passphrase)?;
        let (Some(salz), Some(m), Some(t)) = (h.salz.as_deref(), h.speicher_kib, h.durchlaeufe)
        else {
            return Err(KlientFehler::intern("huelle"));
        };
        let kek = passphrase_kek(passphrase, &aus_b64(salz)?, m, t)?;
        entpacken(&kek, h).ok_or_else(falsche_passphrase)
    }

    /// Whether `passphrase` is the emergency passphrase.
    pub fn ist_notfall(&self, passphrase: &str) -> bool {
        self.hat(Entsperrart::Notfall) && self.mit_art(passphrase, Entsperrart::Notfall).is_ok()
    }

    /// Store key from the passphrase field of the lock screen; `true` = it was the emergency
    /// passphrase. With an emergency wrapper both are always derived, so the time does not tell.
    pub fn mit_passphrase_oder_notfall(
        &self,
        passphrase: &str,
    ) -> Ergebnis<(Speicherschluessel, bool)> {
        let normal = self.mit_passphrase(passphrase);
        let notfall = self
            .hat(Entsperrart::Notfall)
            .then(|| self.mit_art(passphrase, Entsperrart::Notfall));
        match (normal, notfall) {
            (Ok(s), _) => Ok((s, false)),
            (Err(_), Some(Ok(s))) => Ok((s, true)),
            (Err(f), _) => Err(f),
        }
    }

    /// Store key through the platform key (biometric prompt).
    pub fn mit_plattform(&self, p: &dyn Plattformschluessel) -> Ergebnis<Speicherschluessel> {
        let h = self
            .datei
            .huellen
            .iter()
            .find(|h| h.art == Entsperrart::Plattform)
            .ok_or_else(|| {
                KlientFehler::entsperren("Entsperren mit diesem Gerät ist nicht eingerichtet.")
            })?;
        let blob = aus_b64(h.plattform.as_deref().unwrap_or_default())?;
        let roh = Zeroizing::new(p.entpacken(blob).map_err(plattform_fehler)?);
        let kek: Zeroizing<[u8; 32]> = Zeroizing::new(roh.as_slice().try_into().map_err(|_| {
            plattform_fehler(PlattformFehler::Fehlgeschlagen {
                grund: String::new(),
            })
        })?);
        entpacken(&kek, h).ok_or_else(|| {
            plattform_fehler(PlattformFehler::Fehlgeschlagen {
                grund: String::new(),
            })
        })
    }

    /// Store key through any registered passkey (one assertion over all of them).
    pub fn mit_passkey(&self, p: &dyn Passkeys) -> Ergebnis<Speicherschluessel> {
        let erlaubt: Vec<Vec<u8>> = self
            .datei
            .huellen
            .iter()
            .filter_map(|h| h.credential_id.as_deref())
            .map(aus_b64)
            .collect::<Ergebnis<_>>()?;
        if erlaubt.is_empty() {
            return Err(KlientFehler::entsperren(
                "Es ist kein Sicherheitsschlüssel eingerichtet.",
            ));
        }
        let mut a = p
            .pruefen(erlaubt, aus_b64(&self.datei.prf_eingabe)?)
            .map_err(plattform_fehler)?;
        let cid = B64.encode(&a.credential_id);
        let unbekannt = || {
            KlientFehler::entsperren("Dieser Sicherheitsschlüssel gehört nicht zu diesem Konto.")
        };
        let r = (|| {
            let h = self
                .datei
                .huellen
                .iter()
                .find(|h| h.credential_id.as_deref() == Some(&cid))
                .ok_or_else(unbekannt)?;
            entpacken(&*prf_kek(&a.prf, &h.id)?, h).ok_or_else(unbekannt)
        })();
        a.prf.zeroize();
        r
    }
}

/// Writes `bytes` to `pfad` atomically and durably.
pub fn atomar_schreiben(pfad: &Path, bytes: &[u8]) -> Ergebnis<()> {
    use std::io::Write;
    let fehler = |_| KlientFehler::intern("datei schreiben");
    let tmp = pfad.with_extension("neu");
    let mut f = std::fs::File::create(&tmp).map_err(fehler)?;
    f.write_all(bytes).map_err(fehler)?;
    f.sync_all().map_err(fehler)?;
    drop(f);
    std::fs::rename(&tmp, pfad).map_err(fehler)?;
    if let Some(d) = pfad.parent()
        && let Ok(d) = std::fs::File::open(d)
    {
        let _ = d.sync_all();
    }
    Ok(())
}

/// Deletes the wrapper file (and the platform key, if given).
pub fn loeschen(verzeichnis: &Path, p: Option<&Arc<dyn Plattformschluessel>>) -> Ergebnis<()> {
    match std::fs::remove_file(pfad(verzeichnis)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(KlientFehler::intern("huellen loeschen")),
    }
    if let Some(p) = p {
        p.loeschen();
    }
    Ok(())
}

/// Test doubles for the platform callbacks (also used by the integration tests).
#[cfg(any(test, feature = "attrappen"))]
pub mod attrappen {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use aes_gcm::aead::{Aead, KeyInit};
    use aes_gcm::{Aes256Gcm, Nonce};
    use hmac::Mac;

    use super::*;

    /// Platform key in memory: AES-GCM under a random device key; can be "biometrics changed".
    pub struct Plattform {
        pub schluessel: Mutex<Option<[u8; 32]>>,
        pub abbrechen: Mutex<bool>,
    }

    impl Plattform {
        pub fn neu() -> Arc<Self> {
            Arc::new(Self {
                schluessel: Mutex::new(None),
                abbrechen: Mutex::new(false),
            })
        }
    }

    impl Plattformschluessel for Plattform {
        fn verpacken(&self, daten: Vec<u8>) -> Result<Vec<u8>, PlattformFehler> {
            let mut s = self.schluessel.lock().unwrap();
            let k = *s.get_or_insert_with(|| zufall::<32>().unwrap());
            let mut aus = vec![0u8; 12];
            aus.extend(
                Aes256Gcm::new((&k).into())
                    .encrypt(&Nonce::from([0u8; 12]), daten.as_slice())
                    .unwrap(),
            );
            Ok(aus)
        }
        fn entpacken(&self, verpackt: Vec<u8>) -> Result<Vec<u8>, PlattformFehler> {
            if *self.abbrechen.lock().unwrap() {
                return Err(PlattformFehler::Abgebrochen);
            }
            let k = self
                .schluessel
                .lock()
                .unwrap()
                .ok_or(PlattformFehler::Fehlgeschlagen {
                    grund: "kein schluessel".into(),
                })?;
            Aes256Gcm::new((&k).into())
                .decrypt(&Nonce::try_from(&verpackt[..12]).unwrap(), &verpackt[12..])
                .map_err(|_| PlattformFehler::Fehlgeschlagen {
                    grund: "entpacken".into(),
                })
        }
        fn loeschen(&self) {
            *self.schluessel.lock().unwrap() = None;
        }
    }

    /// Passkeys as HMAC-SHA256 secrets per credential id; `naechster` picks who answers.
    pub struct Passkeys {
        pub geheimnisse: Mutex<HashMap<Vec<u8>, [u8; 32]>>,
        pub naechster: Mutex<Option<Vec<u8>>>,
    }

    impl Passkeys {
        pub fn neu() -> Arc<Self> {
            Arc::new(Self {
                geheimnisse: Mutex::new(HashMap::new()),
                naechster: Mutex::new(None),
            })
        }
        fn prf(g: &[u8; 32], eingabe: &[u8]) -> Vec<u8> {
            let mut m = <hmac::Hmac<sha2::Sha256> as hmac::KeyInit>::new_from_slice(g).unwrap();
            m.update(eingabe);
            m.finalize().into_bytes().to_vec()
        }
    }

    impl super::Passkeys for Passkeys {
        fn anlegen(&self, eingabe: Vec<u8>) -> Result<PasskeyAntwort, PlattformFehler> {
            let id = zufall::<16>().unwrap().to_vec();
            let g = zufall::<32>().unwrap();
            self.geheimnisse.lock().unwrap().insert(id.clone(), g);
            Ok(PasskeyAntwort {
                credential_id: id,
                prf: Self::prf(&g, &eingabe),
            })
        }
        fn pruefen(
            &self,
            erlaubt: Vec<Vec<u8>>,
            eingabe: Vec<u8>,
        ) -> Result<PasskeyAntwort, PlattformFehler> {
            let id = self
                .naechster
                .lock()
                .unwrap()
                .clone()
                .ok_or(PlattformFehler::Abgebrochen)?;
            if !erlaubt.contains(&id) {
                return Err(PlattformFehler::Fehlgeschlagen {
                    grund: "nicht erlaubt".into(),
                });
            }
            let g = *self
                .geheimnisse
                .lock()
                .unwrap()
                .get(&id)
                .ok_or(PlattformFehler::Abgebrochen)?;
            Ok(PasskeyAntwort {
                credential_id: id,
                prf: Self::prf(&g, &eingabe),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::attrappen;
    use super::*;
    use crate::tresor::Tresor;

    const M: u32 = kern::passwort::MIN_SPEICHER_KIB;
    const T: u32 = kern::passwort::MIN_DURCHLAEUFE;

    fn oeffnet(dir: &Path, s: &Speicherschluessel) -> bool {
        Tresor::oeffnen(dir, s).is_ok_and(|t| t.lesen("probe").unwrap().is_some())
    }

    #[test]
    fn jede_huelle_allein_entsperrt_und_entfernen_laesst_die_anderen() {
        let dir = tempfile::tempdir().unwrap();
        let s = Speicherschluessel::neu().unwrap();
        Tresor::anlegen(dir.path(), &s)
            .unwrap()
            .schreiben("probe", b"1")
            .unwrap();
        let plattform = attrappen::Plattform::neu();
        let pk = attrappen::Passkeys::neu();

        let mut h = Huellen::neu(dir.path()).unwrap().mit_argon2(M, T);
        h.passphrase_setzen(&s, "korrekt pferd batterie").unwrap();
        h.plattform_setzen(&s, plattform.as_ref()).unwrap();
        let p1 = h.passkey_hinzufuegen(&s, pk.as_ref(), "YubiKey").unwrap();
        h.passkey_hinzufuegen(&s, pk.as_ref(), "iCloud").unwrap();
        assert_eq!(h.wege().len(), 4);
        drop(s);

        // Without any wrapper the store stays closed (another key fails).
        assert!(!oeffnet(dir.path(), &Speicherschluessel::neu().unwrap()));

        let h = Huellen::laden(dir.path()).unwrap().unwrap();
        // Passphrase (NFKC: full-width letters equal ASCII).
        assert!(oeffnet(
            dir.path(),
            &h.mit_passphrase("korrekt pferd batterie").unwrap()
        ));
        assert!(oeffnet(
            dir.path(),
            &h.mit_passphrase("ｋｏｒｒｅｋｔ pferd batterie").unwrap()
        ));
        assert!(matches!(
            h.mit_passphrase("falsch"),
            Err(KlientFehler::Entsperren { .. })
        ));
        // Platform key.
        assert!(oeffnet(
            dir.path(),
            &h.mit_plattform(plattform.as_ref()).unwrap()
        ));
        *plattform.abbrechen.lock().unwrap() = true;
        assert_eq!(
            h.mit_plattform(plattform.as_ref()).unwrap_err().text(),
            "Entsperren abgebrochen."
        );
        *plattform.abbrechen.lock().unwrap() = false;
        // Each passkey.
        let ids: Vec<Vec<u8>> = pk.geheimnisse.lock().unwrap().keys().cloned().collect();
        for id in &ids {
            *pk.naechster.lock().unwrap() = Some(id.clone());
            assert!(oeffnet(dir.path(), &h.mit_passkey(pk.as_ref()).unwrap()));
        }

        // Remove the first passkey and the platform key: the rest keeps working.
        let mut h = h;
        h.entfernen(&p1, None).unwrap();
        let pid = h
            .wege()
            .into_iter()
            .find(|w| w.art == Entsperrart::Plattform)
            .unwrap()
            .id;
        h.entfernen(&pid, Some(plattform.as_ref())).unwrap();
        assert!(plattform.schluessel.lock().unwrap().is_none());
        let pw = h
            .wege()
            .into_iter()
            .find(|w| w.art == Entsperrart::Passphrase)
            .unwrap()
            .id;
        assert!(matches!(
            h.entfernen(&pw, None),
            Err(KlientFehler::Eingabe { .. })
        ));

        let h = Huellen::laden(dir.path()).unwrap().unwrap();
        assert_eq!(h.wege().len(), 2);
        assert!(h.mit_plattform(plattform.as_ref()).is_err());
        let mut gesehen = 0;
        for id in &ids {
            *pk.naechster.lock().unwrap() = Some(id.clone());
            if let Ok(s) = h.mit_passkey(pk.as_ref()) {
                assert!(oeffnet(dir.path(), &s));
                gesehen += 1;
            }
        }
        assert_eq!(gesehen, 1, "removed passkey no longer unlocks");
        assert!(oeffnet(
            dir.path(),
            &h.mit_passphrase("korrekt pferd batterie").unwrap()
        ));
    }

    #[test]
    fn notfall_huelle() {
        let dir = tempfile::tempdir().unwrap();
        let s = Speicherschluessel::neu().unwrap();
        let mut h = Huellen::neu(dir.path()).unwrap().mit_argon2(M, T);
        h.passphrase_setzen(&s, "normal").unwrap();
        let (x, notfall) = h.mit_passphrase_oder_notfall("normal").unwrap();
        assert!(!notfall && x.bytes() == s.bytes());
        assert!(!h.ist_notfall("notfall"));
        h.notfall_setzen(&s, "notfall").unwrap();
        let (x, notfall) = h.mit_passphrase_oder_notfall("notfall").unwrap();
        assert!(notfall && x.bytes() == s.bytes());
        assert!(!h.mit_passphrase_oder_notfall("normal").unwrap().1);
        assert!(h.mit_passphrase_oder_notfall("falsch").is_err());
        assert!(h.mit_passphrase("notfall").is_err());
        // Survives a reload; the passphrase wrapper is untouched.
        let h = Huellen::laden(dir.path()).unwrap().unwrap();
        assert!(h.ist_notfall("notfall") && h.hat(Entsperrart::Passphrase));
    }

    #[test]
    fn passphrase_aendern_und_vertauschte_huelle() {
        let dir = tempfile::tempdir().unwrap();
        let s = Speicherschluessel::neu().unwrap();
        let mut h = Huellen::neu(dir.path()).unwrap().mit_argon2(M, T);
        h.passphrase_setzen(&s, "alt").unwrap();
        h.passphrase_setzen(&s, "neu").unwrap();
        assert!(h.mit_passphrase("alt").is_err());
        assert_eq!(h.mit_passphrase("neu").unwrap().bytes(), s.bytes());
        // A wrapper moved to another id (or kind) no longer opens: id is associated data.
        let mut kopie = h.datei.huellen[0].clone();
        kopie.id = "andere".into();
        let kek = passphrase_kek(
            "neu",
            &aus_b64(kopie.salz.as_deref().unwrap()).unwrap(),
            M,
            T,
        )
        .unwrap();
        assert!(entpacken(&kek, &kopie).is_none());
    }
}
