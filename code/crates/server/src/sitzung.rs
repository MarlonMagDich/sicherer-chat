//! Sessions (split from `konto.rs`, BA-13 T08): creation and the `Authorization: Bearer`
//! extractor.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use rusqlite::{OptionalExtension, params};

use crate::{Fehler, Zustand, aus_b64_fest, b64, hash};

/// Sessions last 30 days (day granularity); then the device logs in again.
pub const SITZUNG_TAGE: i64 = 30;

pub(crate) fn sitzung_anlegen(
    conn: &rusqlite::Connection,
    token: &[u8; 32],
    geraet: i64,
    heute: i64,
) -> Result<(), Fehler> {
    conn.execute(
        "INSERT INTO sitzungen (token_hash, geraet, ablauf_tag) VALUES (?1, ?2, ?3)",
        params![hash(token), geraet, heute + SITZUNG_TAGE],
    )?;
    Ok(())
}

/// Authenticated device (from `Authorization: Bearer <session token>`).
#[derive(Clone, Debug)]
pub struct Sitzung {
    pub geraet: i64,
    pub konto: i64,
    pub token_hash: [u8; 32],
}

impl Sitzung {
    /// Looks up a session token (base64url).
    pub fn pruefen(z: &Zustand, token: &str) -> Result<Self, Fehler> {
        let token: [u8; 32] = aus_b64_fest(token).map_err(|_| Fehler::NichtAngemeldet)?;
        let token_hash = hash(&token);
        let (geraet, konto) = z
            .db()
            .query_row(
                "SELECT s.geraet, g.konto FROM sitzungen s JOIN geraete g ON g.id = s.geraet
                 WHERE s.token_hash = ?1 AND s.ablauf_tag >= ?2",
                params![token_hash, z.heute()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or(Fehler::NichtAngemeldet)?;
        Ok(Self {
            geraet,
            konto,
            token_hash,
        })
    }

    /// Rate-limit key for this session.
    pub fn schluessel(&self, zweck: &str) -> String {
        format!("sitzung:{}:{zweck}", b64(&self.token_hash[..12]))
    }
}

impl FromRequestParts<Zustand> for Sitzung {
    type Rejection = Fehler;

    async fn from_request_parts(parts: &mut Parts, z: &Zustand) -> Result<Self, Fehler> {
        let token = parts
            .headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or(Fehler::NichtAngemeldet)?;
        Self::pruefen(z, token)
    }
}
