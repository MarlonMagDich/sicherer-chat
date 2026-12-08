//! Devices of an account (BA-09, R-11).
//!
//! - `POST /api/geraete/ticket` (session): one-time ticket (32 bytes, 10 minutes, memory only)
//!   that lets one new device join this account. The existing device puts it into the sealed
//!   linking package, so only a device with a valid session can add devices – a removed
//!   device (no session any more) cannot re-add itself although it knows the account keys.
//! - `POST /api/geraete` (no session): the new device registers with the ticket. It proves
//!   possession of its device Ed25519 key and the account ML-DSA-65 key (hybrid signature over
//!   `"sicherer-chat/geraet/v1\0" ‖ challenge ‖ inbox ‖ SHA-256(credential) ‖ ticket`); the
//!   ML-DSA key must be the account's. Returns a session like registration.
//! - `GET /api/geraete` (session): the account's devices: `id`, inbox certificate `ausweis`
//!   (carries the MLS device id), day added, `dieses` for the calling device.
//! - `DELETE /api/geraete/{id}` (session): removes a device of the account – another one, or
//!   the calling device itself (emergency wipe and remote wipe receiver, BA-19) – with its
//!   sessions, key packages and inbox (cascade). Its open relay connection fails on the next
//!   request or notification. The MLS leaves are removed by the client (commits).
//!
//! Device names are not known to the server; they sync encrypted between own devices.

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{delete, post};
use axum::{Json, Router};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::begrenzung::{ClientIp, grenze};
use crate::konto::{
    MAX_CREDENTIAL, NeuesGeraet, Sitzung, herausforderung_verbrauchen, signaturen_pruefen,
    sitzung_anlegen,
};
use crate::{
    Eingabe, Fehler, Pfad, Zustand, attest, aus_b64, aus_b64_fest, b64, hash, postfaecher, zufall,
};

/// Maximum devices per account.
pub const MAX_GERAETE: i64 = 10;
/// Lifetime of a device ticket.
pub const TICKET_SEKUNDEN: u64 = 600;
const MAX_TICKETS: usize = 1000;

pub fn routen() -> Router<Zustand> {
    Router::new()
        .route("/api/geraete", post(hinzufuegen).get(liste))
        .route("/api/geraete/ticket", post(ticket))
        .route("/api/geraete/{id}", delete(entfernen))
}

/// Message the new device signs.
pub fn geraet_nachricht(
    herausforderung: &[u8; 32],
    postfach: &[u8; 32],
    credential: &[u8],
    ticket: &[u8; 32],
) -> Vec<u8> {
    let mut n = b"sicherer-chat/geraet/v1\0".to_vec();
    n.extend_from_slice(herausforderung);
    n.extend_from_slice(postfach);
    n.extend_from_slice(&hash(credential));
    n.extend_from_slice(ticket);
    n
}

fn anzahl(conn: &rusqlite::Connection, konto: i64) -> Result<i64, Fehler> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM geraete WHERE konto = ?1",
        [konto],
        |r| r.get(0),
    )?)
}

async fn ticket(State(z): State<Zustand>, s: Sitzung) -> Result<Json<Value>, Fehler> {
    let jetzt = z.jetzt();
    z.begrenzer.zaehlen(
        s.konto_schluessel("geraeteticket"),
        grenze::GERAETETICKET,
        jetzt,
    )?;
    if anzahl(&z.db(), s.konto)? >= MAX_GERAETE {
        return Err(Fehler::Grenze("geraete_max"));
    }
    let wert = zufall::<32>();
    let mut offen = z.geraete_tickets.lock().unwrap_or_else(|e| e.into_inner());
    offen.retain(|_, (_, ablauf)| *ablauf > jetzt);
    if offen.len() >= MAX_TICKETS {
        return Err(Fehler::ZuViele);
    }
    offen.insert(hash(&wert), (s.konto, jetzt + TICKET_SEKUNDEN));
    Ok(Json(json!({ "ticket": b64(&wert) })))
}

#[derive(Deserialize)]
struct Hinzufuegen {
    ticket: String,
    herausforderung: String,
    geraet: NeuesGeraet,
    /// App Attest / Play Integrity over SHA-256 of the signed message (BA-21, D-27).
    #[serde(default)]
    attestierung: Option<attest::Nachweis>,
}

async fn hinzufuegen(
    State(z): State<Zustand>,
    ip: ClientIp,
    Eingabe(a): Eingabe<Hinzufuegen>,
) -> Result<(StatusCode, Json<Value>), Fehler> {
    let jetzt = z.jetzt();
    ip.zaehlen(
        &z.begrenzer,
        "registrierung",
        Some(a.ticket.as_bytes()),
        grenze::REGISTRIERUNG,
        jetzt,
    )?;
    let abgelehnt = || Fehler::Abgelehnt("geraet_abgelehnt");
    let ticket: [u8; 32] = aus_b64_fest(&a.ticket)?;
    let herausforderung: [u8; 32] = aus_b64_fest(&a.herausforderung)?;
    let ed25519: [u8; 32] = aus_b64_fest(&a.geraet.ed25519)?;
    let mldsa_schluessel = aus_b64(&a.geraet.mldsa)?;
    let credential = aus_b64(&a.geraet.credential)?;
    let postfach: [u8; 32] = aus_b64_fest(&a.geraet.postfach)?;
    if credential.is_empty() || credential.len() > MAX_CREDENTIAL {
        return Err(Fehler::Ungueltig("credential"));
    }
    // Ticket and challenge are single use, also when the rest fails.
    let konto = {
        let mut offen = z.geraete_tickets.lock().unwrap_or_else(|e| e.into_inner());
        offen
            .remove(&hash(&ticket))
            .filter(|(_, ablauf)| *ablauf > jetzt)
            .map(|(k, _)| k)
    };
    let frisch = herausforderung_verbrauchen(&z, &herausforderung);
    let Some(konto) = konto else {
        return Err(abgelehnt());
    };
    let nachricht = geraet_nachricht(&herausforderung, &postfach, &credential, &ticket);
    if !frisch
        || !signaturen_pruefen(
            &ed25519,
            &mldsa_schluessel,
            &nachricht,
            &aus_b64(&a.geraet.signatur_ed25519)?,
            &aus_b64(&a.geraet.signatur_mldsa)?,
        )
    {
        return Err(abgelehnt());
    }
    let stufe = attest::geraet_pruefen(&z, a.attestierung.as_ref(), &nachricht).await?;
    let bestaetigung =
        crate::bestaetigung::fuer(z.konfig.geraeteschluessel.as_deref(), &credential, stufe);
    let heute = z.heute();
    let token = zufall::<32>();
    let name: String = {
        let mut conn = z.db();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // The account key must be the one all devices of the account share.
        let passt: Option<String> = tx
            .query_row(
                "SELECT k.name FROM konten k WHERE k.id = ?1
                 AND EXISTS(SELECT 1 FROM geraete g WHERE g.konto = k.id AND g.mldsa = ?2)",
                params![konto, mldsa_schluessel],
                |r| r.get(0),
            )
            .optional()?;
        let Some(name) = passt else {
            return Err(abgelehnt());
        };
        if anzahl(&tx, konto)? >= MAX_GERAETE {
            return Err(Fehler::Grenze("geraete_max"));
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
        name
    };
    Ok((
        StatusCode::CREATED,
        Json(json!({ "sitzung": b64(&token), "name": name })),
    ))
}

async fn liste(State(z): State<Zustand>, s: Sitzung) -> Result<Json<Value>, Fehler> {
    let conn = z.db();
    let geraete: Vec<Value> = conn
        .prepare(
            "SELECT id, credential, tag, stufe, bestaetigung FROM geraete
             WHERE konto = ?1 ORDER BY id",
        )?
        .query_map([s.konto], |r| {
            let id: i64 = r.get(0)?;
            let ausweis: Vec<u8> = r.get(1)?;
            let tag: i64 = r.get(2)?;
            let stufe: Option<String> = r.get(3)?;
            let bestaetigung: Option<Vec<u8>> = r.get(4)?;
            Ok(json!({
                "id": id,
                "ausweis": b64(&ausweis),
                "tag": tag,
                "dieses": id == s.geraet,
                "stufe": stufe,
                "bestaetigung": bestaetigung.as_deref().map(b64),
            }))
        })?
        .collect::<Result<_, _>>()?;
    Ok(Json(json!({ "geraete": geraete, "max": MAX_GERAETE })))
}

async fn entfernen(
    State(z): State<Zustand>,
    s: Sitzung,
    Pfad(id): Pfad<i64>,
) -> Result<StatusCode, Fehler> {
    let mut conn = z.db();
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    postfaecher::postfaecher_entfernen(&tx, s.konto, Some(id))?;
    let n = tx.execute(
        "DELETE FROM geraete WHERE id = ?1 AND konto = ?2",
        params![id, s.konto],
    )?;
    if n == 0 {
        return Err(Fehler::NichtGefunden);
    }
    tx.commit()?;
    Ok(StatusCode::NO_CONTENT)
}
