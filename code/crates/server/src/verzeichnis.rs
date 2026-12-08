//! Key directory.
//!
//! - `POST /api/schluesselpakete` uploads MLS key packages of the own device (normal ones and
//!   optionally one last-resort package that replaces the previous one).
//! - `GET /api/schluesselpakete` own status incl. the „wenige Schlüsselpakete“ flag.
//! - `GET /api/schluesselpakete/{name}` exact username only: one key package per device of
//!   that account (normal ones are consumed, the last-resort one never), plus each device's
//!   credential and inbox address. Unknown name, malformed name and „no packages“ all answer
//!   the same `nicht_gefunden`; there is no listing or search. Rate-limited per calling account
//!   and per looked-up name.

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::begrenzung::grenze;
use crate::konto::{Sitzung, name_gueltig};
use crate::{Eingabe, Fehler, Pfad, Zustand, aus_b64, b64};

/// Below this many normal key packages the device is asked to upload more.
pub const WENIGE: i64 = 10;
/// Max normal key packages stored per device (concept: 100 + one last-resort).
pub const MAX_GESPEICHERT: i64 = 200;
pub const MAX_PRO_UPLOAD: usize = 100;
pub const MAX_PAKET: usize = 32 * 1024;

pub fn routen() -> Router<Zustand> {
    Router::new()
        .route("/api/schluesselpakete", get(status).post(hochladen))
        .route("/api/schluesselpakete/{name}", get(abrufen))
        .route("/api/verzeichnis/{name}", get(verzeichnis))
}

/// Inbox certificates of all devices of `name` (consumes nothing). Clients check that the
/// account behind a self-asserted username in a contact request really owns that name
/// (BA-13 PA2-02). Limited per account only, so nobody can block lookups of a victim's name.
async fn verzeichnis(
    State(z): State<Zustand>,
    s: Sitzung,
    Pfad(name): Pfad<String>,
) -> Result<Json<Value>, Fehler> {
    z.begrenzer.zaehlen(
        s.konto_schluessel("verzeichnis"),
        grenze::VERZEICHNIS,
        z.jetzt(),
    )?;
    if !name_gueltig(&name) {
        return Err(Fehler::NichtGefunden);
    }
    let conn = z.db();
    let geraete: Vec<(Vec<u8>, Option<Vec<u8>>)> = conn
        .prepare(
            "SELECT g.credential, g.bestaetigung FROM geraete g JOIN konten k ON k.id = g.konto
             WHERE k.name = ?1 ORDER BY g.id",
        )?
        .query_map([&name], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    if geraete.is_empty() {
        return Err(Fehler::NichtGefunden);
    }
    // Same order as `ausweise`; `null` for a device without confirmation (BA-21).
    let ausweise: Vec<String> = geraete.iter().map(|(a, _)| b64(a)).collect();
    let bestaetigungen: Vec<Option<String>> =
        geraete.iter().map(|(_, b)| b.as_deref().map(b64)).collect();
    Ok(Json(
        json!({ "ausweise": ausweise, "bestaetigungen": bestaetigungen }),
    ))
}

/// Device id, credential, inbox address, confirmation (BA-21).
type Verzeichnisgeraet = (i64, Vec<u8>, Vec<u8>, Option<Vec<u8>>);

#[derive(Deserialize)]
struct Hochladen {
    #[serde(default)]
    pakete: Vec<String>,
    reserve: Option<String>,
}

fn status_von(conn: &rusqlite::Connection, geraet: i64) -> Result<Value, Fehler> {
    let (anzahl, reserve): (i64, bool) = conn.query_row(
        "SELECT COUNT(*) FILTER (WHERE letzte_reserve = 0),
                COUNT(*) FILTER (WHERE letzte_reserve = 1) > 0
         FROM schluesselpakete WHERE geraet = ?1",
        [geraet],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(json!({
        "schluesselpakete": anzahl,
        "reserve": reserve,
        "wenige_schluesselpakete": anzahl < WENIGE || !reserve,
    }))
}

async fn status(State(z): State<Zustand>, s: Sitzung) -> Result<Json<Value>, Fehler> {
    Ok(Json(status_von(&z.db(), s.geraet)?))
}

async fn hochladen(
    State(z): State<Zustand>,
    s: Sitzung,
    Eingabe(a): Eingabe<Hochladen>,
) -> Result<Json<Value>, Fehler> {
    if a.pakete.len() > MAX_PRO_UPLOAD {
        return Err(Fehler::Ungueltig("zu_viele"));
    }
    let gueltig = |p: Vec<u8>| {
        if p.is_empty() || p.len() > MAX_PAKET {
            Err(Fehler::Ungueltig("schluesselpaket"))
        } else {
            Ok(p)
        }
    };
    let pakete = a
        .pakete
        .iter()
        .map(|p| aus_b64(p).and_then(gueltig))
        .collect::<Result<Vec<_>, _>>()?;
    let reserve = a
        .reserve
        .as_deref()
        .map(aus_b64)
        .transpose()?
        .map(gueltig)
        .transpose()?;
    let heute = z.heute();
    let mut conn = z.db();
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let vorhanden: i64 = tx.query_row(
        "SELECT COUNT(*) FROM schluesselpakete WHERE geraet = ?1 AND letzte_reserve = 0",
        [s.geraet],
        |r| r.get(0),
    )?;
    if vorhanden + pakete.len() as i64 > MAX_GESPEICHERT {
        return Err(Fehler::Grenze("zu_viele_schluesselpakete"));
    }
    for p in &pakete {
        tx.execute(
            "INSERT INTO schluesselpakete (geraet, paket, letzte_reserve, tag) VALUES (?1, ?2, 0, ?3)",
            params![s.geraet, p, heute],
        )?;
    }
    if let Some(r) = reserve {
        tx.execute(
            "DELETE FROM schluesselpakete WHERE geraet = ?1 AND letzte_reserve = 1",
            [s.geraet],
        )?;
        tx.execute(
            "INSERT INTO schluesselpakete (geraet, paket, letzte_reserve, tag) VALUES (?1, ?2, 1, ?3)",
            params![s.geraet, r, heute],
        )?;
    }
    let status = status_von(&tx, s.geraet)?;
    tx.commit()?;
    Ok(Json(status))
}

async fn abrufen(
    State(z): State<Zustand>,
    s: Sitzung,
    Pfad(name): Pfad<String>,
) -> Result<Json<Value>, Fehler> {
    let jetzt = z.jetzt();
    z.begrenzer.zaehlen(
        s.konto_schluessel("schluesselpakete"),
        grenze::SCHLUESSELPAKETE,
        jetzt,
    )?;
    if !name_gueltig(&name) {
        return Err(Fehler::NichtGefunden);
    }
    // Per caller and looked-up name (PB-02, PB2-02), counted whether the account exists or not
    // (no oracle). Not shared by all callers: one account must not block a victim's lookups.
    // Draining by many accounts only falls back to the reusable last-resort package.
    z.begrenzer.zaehlen(
        s.konto_schluessel(&format!("name:{name}:schluesselpakete")),
        grenze::SCHLUESSELPAKETE_ZIEL,
        jetzt,
    )?;
    let mut conn = z.db();
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let geraete: Vec<Verzeichnisgeraet> = tx
        .prepare(
            "SELECT g.id, g.credential, p.token_hash, g.bestaetigung FROM geraete g
             JOIN konten k ON k.id = g.konto
             JOIN geraete_postfaecher p ON p.geraet = g.id
             WHERE k.name = ?1 AND g.id != ?2 ORDER BY g.id",
        )?
        .query_map(params![name, s.geraet], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut antwort = Vec::new();
    for (geraet, credential, postfach, bestaetigung) in geraete {
        // Oldest normal package first; the last-resort one only when none is left.
        let paket: Option<(i64, Vec<u8>, bool)> = tx
            .query_row(
                "SELECT id, paket, letzte_reserve FROM schluesselpakete WHERE geraet = ?1
                 ORDER BY letzte_reserve, id LIMIT 1",
                [geraet],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((id, paket, reserve)) = paket else {
            continue;
        };
        if !reserve {
            tx.execute("DELETE FROM schluesselpakete WHERE id = ?1", [id])?;
        }
        antwort.push(json!({
            "credential": b64(&credential),
            "postfach": b64(&postfach),
            "schluesselpaket": b64(&paket),
            "bestaetigung": bestaetigung.as_deref().map(b64),
        }));
    }
    // The own account without further devices is a normal case (contact setup asks for the own
    // other devices), not an error; it reveals nothing the caller does not know.
    let eigen: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM konten WHERE id = ?1 AND name = ?2)",
        params![s.konto, name],
        |r| r.get(0),
    )?;
    tx.commit()?;
    if antwort.is_empty() && !eigen {
        return Err(Fehler::NichtGefunden);
    }
    Ok(Json(json!({ "geraete": antwort })))
}
