//! Accounts, devices and sessions.
//!
//! - `POST /api/herausforderung` → fresh 32-byte challenge (memory only, 5 minutes).
//! - `POST /api/konto` registers an account with its first device. Needs a one-time invite
//!   unless the registration switch is `offen` (D-01, R-01). The device proves possession of
//!   both identity keys by signing the challenge with Ed25519 *and* ML-DSA-65 (hybrid), and –
//!   while `CHAT_ATTESTIERUNG=pflicht` – that it is the genuine app with an App Attest / Play
//!   Integrity attestation over SHA-256 of the signed message (`attestierung`, [`attest`],
//!   D-27); only the level is stored with the device.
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

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::begrenzung::{ClientIp, grenze};
use crate::herausforderung::herausforderung;
pub(crate) use crate::herausforderung::herausforderung_verbrauchen;
pub use crate::herausforderung::{MLDSA_KONTEXT, signaturen_pruefen};
pub(crate) use crate::sitzung::sitzung_anlegen;
pub use crate::sitzung::{SITZUNG_TAGE, Sitzung};
use crate::{
    Eingabe, Fehler, Registrierung, Zustand, attest, aus_b64, aus_b64_fest, b64, db, einladungen,
    hash, postfaecher, zufall,
};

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
    /// App Attest / Play Integrity over SHA-256 of the signed message (BA-21, D-27).
    #[serde(default)]
    attestierung: Option<attest::Nachweis>,
}

async fn registrieren(
    State(z): State<Zustand>,
    ip: ClientIp,
    Eingabe(a): Eingabe<Registrierungsanfrage>,
) -> Result<(StatusCode, Json<Value>), Fehler> {
    let jetzt = z.jetzt();
    ip.zaehlen(
        &z.begrenzer,
        "registrierung",
        a.einladung.as_deref().map(str::as_bytes),
        grenze::REGISTRIERUNG,
        jetzt,
    )?;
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
    // Invite checked (not consumed) before attestation: without one, no Play Integrity call
    // (quota) is made on behalf of an anonymous client.
    if modus == Registrierung::Einladung
        && !einladungen::einladung_gueltig(
            &z.db(),
            a.einladung.as_deref().unwrap_or_default(),
            jetzt,
        )?
    {
        return Err(Fehler::Abgelehnt("einladung_ungueltig"));
    }
    // Before the invite is consumed: an unattested client learns nothing and uses up nothing.
    // D-30: the App Review test contact registers with a special operator invite and no
    // attestation; its device is always shown as „Gerät mit Warnung“.
    let ohne = modus == Registrierung::Einladung
        && a.attestierung.is_none()
        && einladungen::einladung_ohne_attestierung(
            &z.db(),
            a.einladung.as_deref().unwrap_or_default(),
            jetzt,
        )?;
    let stufe = if ohne {
        Some(attest::Stufe::Warnung)
    } else {
        attest::geraet_pruefen(&z, a.attestierung.as_ref(), &nachricht).await?
    };
    let bestaetigung =
        crate::bestaetigung::fuer(z.konfig.geraeteschluessel.as_deref(), &credential, stufe);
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
            "INSERT INTO geraete (konto, ed25519, mldsa, credential, tag, stufe, bestaetigung)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                konto,
                ed25519,
                mldsa_schluessel,
                credential,
                heute,
                stufe.map(attest::Stufe::text),
                bestaetigung,
            ],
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
    ip.zaehlen(
        &z.begrenzer,
        "name",
        a.einladung.as_deref().map(str::as_bytes),
        grenze::NAMENSPRUEFUNG,
        jetzt,
    )?;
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
    konto_entfernen(&mut z.db(), s.konto)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Deletes an account with its devices and mailboxes (in-app deletion and operator removal).
fn konto_entfernen(conn: &mut rusqlite::Connection, konto: i64) -> Result<(), Fehler> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Mailbox items are keyed by inbox address / account id, not linked by foreign key (PB-09).
    postfaecher::postfaecher_entfernen(&tx, konto, None)?;
    tx.execute("DELETE FROM konten WHERE id = ?1", [konto])?;
    tx.commit()?;
    Ok(())
}

/// Operator removal after a report (terms of use, BA-23/T12): `server konto entfernen <name>`.
/// `false` if no account has that name.
pub fn entfernen_nach_name(conn: &mut rusqlite::Connection, name: &str) -> Result<bool, Fehler> {
    let id: Option<i64> = conn
        .query_row("SELECT id FROM konten WHERE name = ?1", [name], |r| {
            r.get(0)
        })
        .optional()?;
    match id {
        Some(id) => konto_entfernen(conn, id).map(|_| true),
        None => Ok(false),
    }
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
    // Onion: per device key (BA-20), the login names the device.
    ip.zaehlen(
        &z.begrenzer,
        "anmeldung",
        Some(a.ed25519.as_bytes()),
        grenze::ANMELDUNG,
        jetzt,
    )?;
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
        // A removed device with a queued wipe command gets it – only after proving it holds
        // the device and account keys (BA-21 T06).
        let auftrag: Option<(Vec<u8>, Vec<u8>)> = z
            .db()
            .query_row(
                "SELECT mldsa, befehl FROM loeschauftraege WHERE ed25519 = ?1",
                [ed25519],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((mldsa_schluessel, befehl)) = auftrag
            && frisch
            && signaturen_pruefen(
                &ed25519,
                &mldsa_schluessel,
                &anmelde_nachricht(&herausforderung),
                &aus_b64(&a.signatur_ed25519)?,
                &aus_b64(&a.signatur_mldsa)?,
            )
        {
            return Err(Fehler::Entfernt(b64(&befehl)));
        }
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
