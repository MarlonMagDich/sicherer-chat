//! Free functions and the device-linking object of the wasm API.

use js_sys::Uint8Array;
use wasm_bindgen::prelude::*;
use zeroize::Zeroize;

use super::{b, f, obj};
use crate::sitzung::{self, Sitzung};

/// Pending device link on the new device (BA-09).
#[wasm_bindgen]
pub struct Kopplung {
    k: Option<crate::kopplung::Kopplung>,
    pub(super) fertig: Option<Sitzung>,
}

#[wasm_bindgen]
impl Kopplung {
    pub fn neu() -> Result<Kopplung, JsError> {
        Ok(Kopplung {
            k: Some(crate::kopplung::Kopplung::neu().map_err(f)?),
            fertig: None,
        })
    }

    /// `{ code, kanal }`: QR payload and the 16-byte server channel id.
    pub fn code(&self) -> Result<JsValue, JsError> {
        let k = self
            .k
            .as_ref()
            .ok_or_else(|| JsError::new("linking used"))?;
        Ok(obj(&[
            ("code", b(&k.code().map_err(f)?)),
            ("kanal", b(&k.kanal())),
        ]))
    }

    /// Opens the package (single use); returns the sync snapshot. Then [`Kern::aus_kopplung`].
    pub fn abschliessen(&mut self, umschlag: &[u8]) -> Result<Uint8Array, JsError> {
        let k = self.k.take().ok_or_else(|| JsError::new("linking used"))?;
        let (s, daten) = k.abschliessen(umschlag).map_err(f)?;
        self.fertig = Some(s);
        Ok(Uint8Array::from(&daten[..]))
    }
}

/// Self-test of the crypto core (start page).
#[wasm_bindgen]
pub fn selbsttest() -> Result<String, JsError> {
    sitzung::selbsttest().map_err(f)
}

/// Argon2id key (32 bytes) for the local store (BA-05); the password copy is zeroised.
#[wasm_bindgen]
pub fn argon2id(
    mut passwort: Vec<u8>,
    salz: &[u8],
    speicher_kib: u32,
    durchlaeufe: u32,
) -> Result<Uint8Array, JsError> {
    let k = crate::passwort::argon2id(&passwort, salz, speicher_kib, durchlaeufe);
    passwort.zeroize();
    Ok(Uint8Array::from(&k.map_err(f)?[..]))
}

/// New release key (64-byte secret; BA-10, used by `werkzeuge/release.mjs` only).
#[wasm_bindgen(js_name = releaseNeu)]
pub fn release_neu() -> Result<Uint8Array, JsError> {
    Ok(Uint8Array::from(&crate::release::neu().map_err(f)?[..]))
}

/// Public key of a release key; the secret copy is zeroised.
#[wasm_bindgen(js_name = releaseOeffentlich)]
pub fn release_oeffentlich(mut geheim: Vec<u8>) -> Result<Uint8Array, JsError> {
    let r = crate::release::oeffentlich(&geheim);
    geheim.zeroize();
    Ok(Uint8Array::from(&r.map_err(f)?[..]))
}

/// Hybrid release signature over a manifest; the secret copy is zeroised.
#[wasm_bindgen(js_name = releaseSignieren)]
pub fn release_signieren(mut geheim: Vec<u8>, manifest: &[u8]) -> Result<Uint8Array, JsError> {
    let r = crate::release::signieren(&geheim, manifest);
    geheim.zeroize();
    Ok(Uint8Array::from(&r.map_err(f)?[..]))
}

/// `true` only if both halves of a release signature verify (service worker).
#[wasm_bindgen(js_name = releasePruefen)]
pub fn release_pruefen(oeffentlich: &[u8], manifest: &[u8], signatur: &[u8]) -> bool {
    crate::release::pruefen(oeffentlich, manifest, signatur).is_ok()
}

/// New report key pair (BA-14; `werkzeuge/meldestelle.mjs` only): `{ geheim, oeffentlich }`.
#[wasm_bindgen(js_name = meldestelleNeu)]
pub fn meldestelle_neu() -> Result<JsValue, JsError> {
    let a = crate::anbieter::Anbieter::neu().map_err(f)?;
    let k = crate::umschlag::Postfachschluessel::neu(&a).map_err(f)?;
    let geheim = k.exportieren().map_err(f)?;
    Ok(obj(&[
        ("geheim", b(&geheim)),
        ("oeffentlich", b(k.oeffentlich())),
    ]))
}

/// Seals a report to the operator's report key (envelope type `Meldung`).
#[wasm_bindgen(js_name = meldungVerschliessen)]
pub fn meldung_verschliessen(betreiber: &[u8], nutzlast: &[u8]) -> Result<Uint8Array, JsError> {
    let a = crate::anbieter::Anbieter::neu().map_err(f)?;
    let u = crate::umschlag::meldung_verschliessen(&a, betreiber, nutzlast).map_err(f)?;
    Ok(Uint8Array::from(&u[..]))
}

/// Operator: opens a report; the secret copy is zeroised.
#[wasm_bindgen(js_name = meldungOeffnen)]
pub fn meldung_oeffnen(mut geheim: Vec<u8>, umschlag: &[u8]) -> Result<Uint8Array, JsError> {
    let a = crate::anbieter::Anbieter::neu().map_err(f);
    let r = a.and_then(|a| crate::umschlag::meldung_oeffnen(&a, &geheim, umschlag).map_err(f));
    geheim.zeroize();
    Ok(Uint8Array::from(&r?[..]))
}

/// Whether `bytes` is an MLS application message; the ephemeral relay path (`tippt`, AE-23)
/// accepts nothing else.
#[wasm_bindgen(js_name = istAnwendung)]
pub fn ist_anwendung(bytes: &[u8]) -> bool {
    crate::nachricht::ist_anwendung(bytes)
}
