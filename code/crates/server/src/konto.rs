//! Accounts, devices and sessions.
//!
//! - `POST /api/herausforderung` → fresh 32-byte challenge (memory only, 5 minutes).
//! - `POST /api/konto` registers an account with its first device. Needs a one-time invite
//!   unless the registration switch is `offen` (D-01, R-01). The device proves possession of
//!   both identity keys by signing the challenge with Ed25519 *and* ML-DSA-65 (hybrid).
//! - `POST /api/anmeldung` device login: challenge signed with both device keys → session.
//! - `POST /api/abmeldung` ends the session.
//! - `POST /api/name` username availability for the registration form; in invite mode only
//!   with a valid (not consumed) invite, so names cannot be probed without one.
//! - `DELETE /api/konto` deletes the session's account with all devices, sessions, key
//!   packages, invites and mailboxes (cascade).
//!
//! Signed messages (ML-DSA context `sicherer-chat/server/v1`):
//! - registration: `"sicherer-chat/konto/v1\0" ‖ challenge ‖ inbox ‖ SHA-256(credential) ‖ name`
//! - login: `"sicherer-chat/anmeldung/v1\0" ‖ challenge`

use axum::extract::{FromRequestParts, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::routing::post;
use axum::{Json, Router};
use libcrux_ml_dsa::ml_dsa_65 as mldsa;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::begrenzung::{ClientIp, grenze};
use crate::{
    Eingabe, Fehler, Registrierung, Zustand, aus_b64, aus_b64_fest, b64, db, einladungen, hash,
    zufall,
};

pub const MLDSA_KONTEXT: &[u8] = b"sicherer-chat/server/v1";
const HERAUSFORDERUNG_SEKUNDEN: u64 = 300;
const MAX_HERAUSFORDERUNGEN: usize = 10_000;
/// Sessions last 30 days (day granularity); then the device logs in again.
pub const SITZUNG_TAGE: i64 = 30;
/// Maximum size of the opaque MLS credential.
pub const MAX_CREDENTIAL: usize = 16 * 1024;

pub fn routen() -> Router<Zustand> {
    Router::new()
        .route("/api/herausforderung", post(herausforderung))
        .route("/api/konto", post(registrieren).delete(loeschen))
        .route("/api/name", post(name_frei))
        .route("/api/anmeldung", post(anmelden))
        .route("/api/abmeldung", post(abmelden))
}

/// Username rule `[a-z0-9_.]{3,32}`.
pub fn name_gueltig(name: &str) -> bool {
    (3..=32).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
}

/// Effective registration mode: CLI setting in the database, else `CHAT_REGISTRIERUNG`.
pub fn registrierung(z: &Zustand) -> Result<Registrierung, Fehler> {
    let gesetzt = db::einstellung(&z.db(), "registrierung")?;
    Ok(gesetzt
        .as_deref()
        .and_then(Registrierung::lesen)
        .unwrap_or(z.konfig.registrierung))
}

async fn herausforderung(State(z): State<Zustand>, ip: ClientIp) -> Result<Json<Value>, Fehler> {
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

/// Message a new device signs at registration.
pub fn registrierungs_nachricht(
    herausforderung: &[u8; 32],
    postfach: &[u8; 32],
    credential: &[u8],
    name: &str,
) -> Vec<u8> {
    let mut n = b"sicherer-chat/konto/v1\0".to_vec();
    n.extend_from_slice(herausforderung);
    n.extend_from_slice(postfach);
    n.extend_from_slice(&hash(credential));
    n.extend_from_slice(name.as_bytes());
    n
}

/// Message a device signs to log in.
pub fn anmelde_nachricht(herausforderung: &[u8; 32]) -> Vec<u8> {
    let mut n = b"sicherer-chat/anmeldung/v1\0".to_vec();
    n.extend_from_slice(herausforderung);
    n
}

#[derive(Deserialize)]
pub(crate) struct NeuesGeraet {
    pub(crate) ed25519: String,
    pub(crate) mldsa: String,
    pub(crate) credential: String,
    /// SHA-256 of the device inbox token (public inbox address).
    pub(crate) postfach: String,
    pub(crate) signatur_ed25519: String,
    pub(crate) signatur_mldsa: String,
}

#[derive(Deserialize)]
struct Registrierungsanfrage {
    name: String,
    einladung: Option<String>,
    herausforderung: String,
    geraet: NeuesGeraet,
}

async fn registrieren(
    State(z): State<Zustand>,
    ip: ClientIp,
    Eingabe(a): Eingabe<Registrierungsanfrage>,
) -> Result<(StatusCode, Json<Value>), Fehler> {
    let jetzt = z.jetzt();
    z.begrenzer
        .zaehlen(ip.schluessel("registrierung"), grenze::REGISTRIERUNG, jetzt)?;
    if !name_gueltig(&a.name) {
        return Err(Fehler::Ungueltig("name"));
    }
    let herausforderung: [u8; 32] = aus_b64_fest(&a.herausforderung)?;
    let ed25519: [u8; 32] = aus_b64_fest(&a.geraet.ed25519)?;
    let mldsa_schluessel = aus_b64(&a.geraet.mldsa)?;
    let credential = aus_b64(&a.geraet.credential)?;
    let postfach: [u8; 32] = aus_b64_fest(&a.geraet.postfach)?;
    if credential.is_empty() || credential.len() > MAX_CREDENTIAL {
        return Err(Fehler::Ungueltig("credential"));
    }
    let nachricht = registrierungs_nachricht(&herausforderung, &postfach, &credential, &a.name);
    if !herausforderung_verbrauchen(&z, &herausforderung)
        || !signaturen_pruefen(
            &ed25519,
            &mldsa_schluessel,
            &nachricht,
            &aus_b64(&a.geraet.signatur_ed25519)?,
            &aus_b64(&a.geraet.signatur_mldsa)?,
        )
    {
        return Err(Fehler::Abgelehnt("signatur_ungueltig"));
    }
    let modus = registrierung(&z)?;
    let heute = z.heute();
    let token = zufall::<32>();
    {
        let mut conn = z.db();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Invite first: without a valid invite nobody learns whether a name is taken.
        if modus == Registrierung::Einladung {
            let code = a.einladung.as_deref().unwrap_or_default();
            einladungen::einladung_einloesen(&tx, code, jetzt)?;
        }
        if einladungen::konto_zu_name(&tx, &a.name)?.is_some() {
            return Err(Fehler::NameVergeben);
        }
        let belegt: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM geraete WHERE ed25519 = ?1)
                 OR EXISTS(SELECT 1 FROM geraete_postfaecher WHERE token_hash = ?2)",
            params![ed25519, postfach],
            |r| r.get(0),
        )?;
        if belegt {
            return Err(Fehler::Ungueltig("geraet_vorhanden"));
        }
        tx.execute(
            "INSERT INTO konten (name, tag) VALUES (?1, ?2)",
            params![a.name, heute],
        )?;
        let konto = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO anfrage_postfaecher (konto) VALUES (?1)",
            [konto],
        )?;
        tx.execute(
            "INSERT INTO geraete (konto, ed25519, mldsa, credential, tag) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![konto, ed25519, mldsa_schluessel, credential, heute],
        )?;
        let geraet = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO geraete_postfaecher (token_hash, geraet) VALUES (?1, ?2)",
            params![postfach, geraet],
        )?;
        sitzung_anlegen(&tx, &token, geraet, heute)?;
        tx.commit()?;
    }
    Ok((
        StatusCode::CREATED,
        Json(json!({ "sitzung": b64(&token), "name": a.name })),
    ))
}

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

#[derive(Deserialize)]
struct Namensanfrage {
    name: String,
    einladung: Option<String>,
}

async fn name_frei(
    State(z): State<Zustand>,
    ip: ClientIp,
    Eingabe(a): Eingabe<Namensanfrage>,
) -> Result<Json<Value>, Fehler> {
    let jetzt = z.jetzt();
    z.begrenzer
        .zaehlen(ip.schluessel("name"), grenze::NAMENSPRUEFUNG, jetzt)?;
    let modus = registrierung(&z)?;
    let conn = z.db();
    if modus == Registrierung::Einladung
        && !einladungen::einladung_gueltig(
            &conn,
            a.einladung.as_deref().unwrap_or_default(),
            jetzt,
        )?
    {
        return Err(Fehler::Abgelehnt("einladung_ungueltig"));
    }
    if !name_gueltig(&a.name) {
        return Err(Fehler::Ungueltig("name"));
    }
    let frei = einladungen::konto_zu_name(&conn, &a.name)?.is_none();
    Ok(Json(json!({ "frei": frei })))
}

async fn loeschen(State(z): State<Zustand>, s: Sitzung) -> Result<StatusCode, Fehler> {
    z.db()
        .execute("DELETE FROM konten WHERE id = ?1", [s.konto])?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Anmeldeanfrage {
    ed25519: String,
    herausforderung: String,
    signatur_ed25519: String,
    signatur_mldsa: String,
}

async fn anmelden(
    State(z): State<Zustand>,
    ip: ClientIp,
    Eingabe(a): Eingabe<Anmeldeanfrage>,
) -> Result<Json<Value>, Fehler> {
    let jetzt = z.jetzt();
    z.begrenzer
        .zaehlen(ip.schluessel("anmeldung"), grenze::ANMELDUNG, jetzt)?;
    let abgelehnt = || Fehler::Abgelehnt("anmeldung_fehlgeschlagen");
    let herausforderung: [u8; 32] = aus_b64_fest(&a.herausforderung)?;
    let ed25519: [u8; 32] = aus_b64_fest(&a.ed25519)?;
    let gefunden: Option<(i64, Vec<u8>, String)> = z
        .db()
        .query_row(
            "SELECT g.id, g.mldsa, k.name FROM geraete g JOIN konten k ON k.id = g.konto
             WHERE g.ed25519 = ?1",
            [ed25519],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let frisch = herausforderung_verbrauchen(&z, &herausforderung);
    let Some((geraet, mldsa_schluessel, name)) = gefunden else {
        return Err(abgelehnt());
    };
    if !frisch
        || !signaturen_pruefen(
            &ed25519,
            &mldsa_schluessel,
            &anmelde_nachricht(&herausforderung),
            &aus_b64(&a.signatur_ed25519)?,
            &aus_b64(&a.signatur_mldsa)?,
        )
    {
        return Err(abgelehnt());
    }
    let token = zufall::<32>();
    sitzung_anlegen(&z.db(), &token, geraet, z.heute())?;
    Ok(Json(json!({ "sitzung": b64(&token), "name": name })))
}

async fn abmelden(State(z): State<Zustand>, s: Sitzung) -> Result<StatusCode, Fehler> {
    z.db().execute(
        "DELETE FROM sitzungen WHERE token_hash = ?1",
        [s.token_hash],
    )?;
    Ok(StatusCode::NO_CONTENT)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namensregel() {
        for gut in ["abc", "a.b_c9", &"x".repeat(32)] {
            assert!(name_gueltig(gut), "{gut}");
        }
        for schlecht in ["ab", "Abc", "a-b", "äbc", "a b", &"x".repeat(33), ""] {
            assert!(!name_gueltig(schlecht), "{schlecht}");
        }
    }
}
