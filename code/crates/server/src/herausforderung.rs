//! Login/registration challenges and the hybrid signature check (split from `konto.rs`,
//! BA-13 T08).
//!
//! - `POST /api/herausforderung` → fresh 32-byte challenge, valid 5 minutes, single use.
//!
//! Challenges are stateless (PB-04): `nonce[12] ‖ expiry u32 BE ‖ tag[16]`, tag = the first 16
//! bytes of HMAC-SHA256 under a random key made at server start (a restart invalidates open
//! challenges). Issuing stores nothing, so no client can fill a store and lock others out. Only
//! consumed challenges are remembered until their expiry (replay cache); its size is bounded
//! by the IP rate limits of the endpoints that consume them.

use std::collections::HashMap;
use std::sync::Mutex;

use axum::Json;
use axum::extract::State;
use hmac::{Hmac, KeyInit, Mac};
use libcrux_ml_dsa::ml_dsa_65 as mldsa;
use serde_json::{Value, json};
use sha2::Sha256;

use crate::begrenzung::{ClientIp, grenze};
use crate::{Fehler, Zustand, b64, zufall};

pub const MLDSA_KONTEXT: &[u8] = b"sicherer-chat/server/v1";
pub const HERAUSFORDERUNG_SEKUNDEN: u64 = 300;
/// Replay cache bound; when full (after dropping expired entries) consumption fails closed.
pub const MAX_VERBRAUCHT: usize = 100_000;

/// Challenge key and replay cache (memory only).
pub struct Herausforderungen {
    schluessel: [u8; 32],
    verbraucht: Mutex<HashMap<[u8; 32], u64>>,
    kapazitaet: usize,
}

impl Default for Herausforderungen {
    fn default() -> Self {
        Self::mit_kapazitaet(MAX_VERBRAUCHT)
    }
}

impl Herausforderungen {
    /// Fresh random key; at most `kapazitaet` consumed challenges remembered.
    pub fn mit_kapazitaet(kapazitaet: usize) -> Self {
        Self {
            schluessel: zufall::<32>(),
            verbraucht: Mutex::default(),
            kapazitaet,
        }
    }

    fn mac(&self, kopf: &[u8]) -> Hmac<Sha256> {
        let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(&self.schluessel)
            .expect("HMAC accepts any key length");
        m.update(b"sicherer-chat/herausforderung/v1\0");
        m.update(kopf);
        m
    }

    /// A new challenge valid until `jetzt + HERAUSFORDERUNG_SEKUNDEN`.
    pub fn ausstellen(&self, jetzt: u64) -> [u8; 32] {
        let mut wert = [0u8; 32];
        wert[..12].copy_from_slice(&zufall::<12>());
        let ablauf = (jetzt + HERAUSFORDERUNG_SEKUNDEN).min(u32::MAX as u64) as u32;
        wert[12..16].copy_from_slice(&ablauf.to_be_bytes());
        let tag = self.mac(&wert[..16]).finalize().into_bytes();
        wert[16..].copy_from_slice(&tag[..16]);
        wert
    }

    /// Accepts a challenge once: authentic, not expired, not consumed before.
    pub fn verbrauchen(&self, wert: &[u8; 32], jetzt: u64) -> bool {
        let ablauf = u32::from_be_bytes([wert[12], wert[13], wert[14], wert[15]]) as u64;
        if ablauf <= jetzt
            || self
                .mac(&wert[..16])
                .verify_truncated_left(&wert[16..])
                .is_err()
        {
            return false;
        }
        let mut v = self.verbraucht.lock().unwrap_or_else(|e| e.into_inner());
        if v.len() >= self.kapazitaet {
            v.retain(|_, a| *a > jetzt);
            if v.len() >= self.kapazitaet {
                // PB2-01: no lockout of all logins. Forget the eighth that expires first; a
                // replay of one of those still needs the signed message (TLS-protected) within
                // its remaining lifetime of at most 5 minutes.
                let mut alle: Vec<([u8; 32], u64)> = v.iter().map(|(k, a)| (*k, *a)).collect();
                alle.sort_unstable_by_key(|(_, a)| *a);
                for (k, _) in alle.into_iter().take(self.kapazitaet / 8 + 1) {
                    v.remove(&k);
                }
            }
        }
        v.insert(*wert, ablauf).is_none()
    }

    /// Drops expired entries of the replay cache (hourly task).
    pub fn aufraeumen(&self, jetzt: u64) {
        self.verbraucht
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|_, a| *a > jetzt);
    }
}

pub(crate) async fn herausforderung(
    State(z): State<Zustand>,
    ip: ClientIp,
) -> Result<Json<Value>, Fehler> {
    let jetzt = z.jetzt();
    // Names nothing: on the onion path only the shared bucket applies (BA-20).
    ip.zaehlen(
        &z.begrenzer,
        "herausforderung",
        None,
        grenze::HERAUSFORDERUNG,
        jetzt,
    )?;
    let wert = z.herausforderungen.ausstellen(jetzt);
    Ok(Json(json!({ "herausforderung": b64(&wert) })))
}

/// Consumes a challenge (single use); false if forged, expired or already used.
pub(crate) fn herausforderung_verbrauchen(z: &Zustand, wert: &[u8; 32]) -> bool {
    z.herausforderungen.verbrauchen(wert, z.jetzt())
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
