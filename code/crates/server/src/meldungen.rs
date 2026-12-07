//! Reports („Melden“, BA-14 T06): a user forwards chosen messages, sealed on the device to the
//! operator's report key (kern envelope type `Meldung`, HPKE X-Wing). The server stores only
//! the ciphertext and the day; it cannot read reports and stores no reporter link (the account
//! is used only for the rate limit). The operator reads them with `server meldungen` on the
//! host and opens them off the server (`kern` bin `meldestelle`, key from the vault).
//!
//! - `POST /api/meldungen {daten}` (session): `daten` = envelope, base64url, ≤ [`MAX_MELDUNG`].

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::post;
use rusqlite::params;
use serde::Deserialize;

use crate::begrenzung::grenze;
use crate::sitzung::Sitzung;
use crate::{Eingabe, Fehler, Zustand, aus_b64, b64};

/// Largest accepted report envelope (≤ 64 KiB padded text plus HPKE overhead).
pub const MAX_MELDUNG: usize = 80 * 1024;
/// Reports are deleted after this many days, read or not.
pub const AUFBEWAHRUNG_TAGE: i64 = 90;

pub fn routen() -> Router<Zustand> {
    Router::new().route("/api/meldungen", post(einreichen))
}

#[derive(Deserialize)]
struct Meldung {
    daten: String,
}

async fn einreichen(
    State(z): State<Zustand>,
    s: Sitzung,
    Eingabe(m): Eingabe<Meldung>,
) -> Result<StatusCode, Fehler> {
    z.begrenzer
        .zaehlen(s.konto_schluessel("meldung"), grenze::MELDUNG, z.jetzt())?;
    if m.daten.len() > MAX_MELDUNG.div_ceil(3) * 4 {
        return Err(Fehler::ZuGross);
    }
    let daten = aus_b64(&m.daten)?;
    if daten.is_empty() || daten.len() > MAX_MELDUNG {
        return Err(Fehler::Ungueltig("daten"));
    }
    let heute = z.heute();
    let db = z.db();
    db.execute(
        "DELETE FROM meldungen WHERE tag < ?1",
        [heute - AUFBEWAHRUNG_TAGE],
    )?;
    db.execute(
        "INSERT INTO meldungen (daten, tag) VALUES (?1, ?2)",
        params![daten, heute],
    )?;
    tracing::info!("report received");
    Ok(StatusCode::NO_CONTENT)
}

/// Operator: all stored reports as lines `<id> <day> <envelope base64url>`.
pub fn liste(z: &Zustand) -> Result<String, Fehler> {
    let db = z.db();
    let mut q = db.prepare("SELECT id, tag, daten FROM meldungen ORDER BY id")?;
    let zeilen: Vec<String> = q
        .query_map([], |r| {
            Ok(format!(
                "{} {} {}",
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                b64(&r.get::<_, Vec<u8>>(2)?)
            ))
        })?
        .collect::<Result<_, _>>()?;
    Ok(zeilen.join("\n"))
}

/// Operator: deletes one report after it was handled.
pub fn loeschen(z: &Zustand, id: i64) -> Result<bool, Fehler> {
    Ok(z.db()
        .execute("DELETE FROM meldungen WHERE id = ?1", [id])?
        == 1)
}
