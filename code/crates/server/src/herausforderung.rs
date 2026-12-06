//! Login/registration challenges and the hybrid signature check (split from `konto.rs`,
//! BA-13 T08).
//!
//! - `POST /api/herausforderung` → fresh 32-byte challenge (memory only, 5 minutes).

use axum::Json;
use axum::extract::State;
use libcrux_ml_dsa::ml_dsa_65 as mldsa;
use serde_json::{Value, json};

use crate::begrenzung::{ClientIp, grenze};
use crate::{Fehler, Zustand, b64, zufall};

pub const MLDSA_KONTEXT: &[u8] = b"sicherer-chat/server/v1";
const HERAUSFORDERUNG_SEKUNDEN: u64 = 300;
const MAX_HERAUSFORDERUNGEN: usize = 10_000;

pub(crate) async fn herausforderung(
    State(z): State<Zustand>,
    ip: ClientIp,
) -> Result<Json<Value>, Fehler> {
    let jetzt = z.jetzt();
    z.begrenzer.zaehlen(
        ip.schluessel("herausforderung"),
        grenze::HERAUSFORDERUNG,
        jetzt,
    )?;
    let wert = zufall::<32>();
    let mut offen = z
        .herausforderungen
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    offen.retain(|_, ablauf| *ablauf > jetzt);
    if offen.len() >= MAX_HERAUSFORDERUNGEN {
        return Err(Fehler::ZuViele);
    }
    offen.insert(wert, jetzt + HERAUSFORDERUNG_SEKUNDEN);
    Ok(Json(json!({ "herausforderung": b64(&wert) })))
}

/// Takes a challenge out of the store (single use); false if unknown or expired.
pub(crate) fn herausforderung_verbrauchen(z: &Zustand, wert: &[u8; 32]) -> bool {
    let mut offen = z
        .herausforderungen
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    offen.remove(wert).is_some_and(|ablauf| ablauf > z.jetzt())
}

/// Verifies the hybrid signature: both Ed25519 and ML-DSA-65 must be valid.
pub fn signaturen_pruefen(
    ed25519: &[u8; 32],
    mldsa_schluessel: &[u8],
    nachricht: &[u8],
    sig_ed25519: &[u8],
    sig_mldsa: &[u8],
) -> bool {
    let (Ok(sig_ed), Ok(vk), Ok(sig_ml)) = (
        <[u8; 64]>::try_from(sig_ed25519),
        <[u8; mldsa::MLDSA65VerificationKey::len()]>::try_from(mldsa_schluessel),
        <[u8; mldsa::MLDSA65Signature::len()]>::try_from(sig_mldsa),
    ) else {
        return false;
    };
    libcrux_ed25519::verify(nachricht, ed25519, &sig_ed).is_ok()
        && mldsa::verify(
            &mldsa::MLDSA65VerificationKey::new(vk),
            nachricht,
            MLDSA_KONTEXT,
            &mldsa::MLDSA65Signature::new(sig_ml),
        )
        .is_ok()
}
