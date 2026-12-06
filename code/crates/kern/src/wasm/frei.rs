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
