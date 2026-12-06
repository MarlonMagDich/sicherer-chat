//! Encrypted blobs (images, files; R-07). The client encrypts with a random key that travels
//! inside the MLS message; the server sees only padded ciphertext.
//!
//! - `POST /api/dateien?erwartet=k` streams the body to disk (≤ 25 MiB plus padding) and
//!   returns a random 32-byte capability. Only SHA-256 of it is stored (file name and row id).
//!   `erwartet` = number of recipient devices (all leaves of the group but the sender's).
//! - `GET /api/dateien/{capability}?leser=<id>` streams the blob (any number of times).
//! - `POST /api/dateien/{capability}/quittung {leser}`: the device verified hash and decryption;
//!   after `erwartet` distinct readers acknowledged, the blob is deleted. Unfetched blobs are
//!   deleted after the retention period by `ablauf.rs`.

use std::path::PathBuf;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::StreamExt;
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde_json::json;
use tokio::io::AsyncWriteExt;

use crate::begrenzung::grenze;
use crate::konto::Sitzung;
use crate::ordnung::MAX_ERWARTET;
use crate::{
    Abfrage, Eingabe, Fehler, Pfad, Zustand, aus_b64, aus_b64_fest, b64, hash, kontingent, zufall,
};

/// 25 MiB of content plus room for padding and per-chunk AEAD overhead.
pub const MAX_DATEI: u64 = 25 * 1024 * 1024 + 512 * 1024;

pub fn routen() -> Router<Zustand> {
    Router::new()
        .route(
            "/api/dateien",
            post(hochladen).layer(DefaultBodyLimit::disable()),
        )
        .route("/api/dateien/{datei}", get(herunterladen))
        .route("/api/dateien/{datei}/quittung", post(quittieren))
}

fn hex(daten: &[u8]) -> String {
    daten.iter().map(|b| format!("{b:02x}")).collect()
}

/// Path of a blob by its id (SHA-256 of the capability).
pub fn pfad(z: &Zustand, id: &[u8]) -> PathBuf {
    z.konfig.dateien().join(hex(id))
}

#[derive(Deserialize)]
struct Hochladen {
    erwartet: i64,
}

async fn hochladen(
    State(z): State<Zustand>,
    s: Sitzung,
    Abfrage(q): Abfrage<Hochladen>,
    body: Body,
) -> Result<(StatusCode, Json<serde_json::Value>), Fehler> {
    z.begrenzer
        .zaehlen(s.schluessel("datei"), grenze::DATEI, z.jetzt())?;
    if !(1..=MAX_ERWARTET).contains(&q.erwartet) {
        return Err(Fehler::Ungueltig("erwartet"));
    }
    kontingent::platz_pruefen(&z)?;
    let temp = z
        .konfig
        .dateien()
        .join(format!(".hochladen-{}", hex(&zufall::<16>())));
    let groesse = match schreiben(&temp, body)
        .await
        .and_then(|g| kontingent::datei(&z, &s, g).map(|()| g))
    {
        Ok(g) if g > 0 => g,
        anderes => {
            let _ = tokio::fs::remove_file(&temp).await;
            return Err(anderes.err().unwrap_or(Fehler::Ungueltig("leer")));
        }
    };
    let faehigkeit = zufall::<32>();
    let id = hash(&faehigkeit);
    tokio::fs::rename(&temp, pfad(&z, &id)).await?;
    z.db().execute(
        "INSERT INTO dateien (id, groesse, erwartet, tag) VALUES (?1, ?2, ?3, ?4)",
        params![id, groesse as i64, q.erwartet, z.heute()],
    )?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "datei": b64(&faehigkeit), "groesse": groesse })),
    ))
}

async fn schreiben(ziel: &std::path::Path, body: Body) -> Result<u64, Fehler> {
    let mut datei = tokio::fs::File::create(ziel).await?;
    let mut strom = body.into_data_stream();
    let mut groesse = 0u64;
    while let Some(stueck) = strom.next().await {
        let stueck = stueck.map_err(|_| Fehler::Ungueltig("body"))?;
        groesse += stueck.len() as u64;
        if groesse > MAX_DATEI {
            return Err(Fehler::ZuGross);
        }
        datei.write_all(&stueck).await?;
    }
    datei.sync_all().await?;
    Ok(groesse)
}

#[derive(Deserialize)]
struct Herunterladen {
    leser: String,
}

/// Reader id: 16–32 random bytes per device (unlinkable to the account by the blob store).
fn leser_lesen(leser: &str) -> Result<Vec<u8>, Fehler> {
    let l = aus_b64(leser)?;
    if !(16..=32).contains(&l.len()) {
        return Err(Fehler::Ungueltig("leser"));
    }
    Ok(l)
}

async fn herunterladen(
    State(z): State<Zustand>,
    _s: Sitzung,
    Pfad(datei): Pfad<String>,
    Abfrage(q): Abfrage<Herunterladen>,
) -> Result<Response, Fehler> {
    let faehigkeit: [u8; 32] = aus_b64_fest(&datei).map_err(|_| Fehler::NichtGefunden)?;
    leser_lesen(&q.leser)?;
    let id = hash(&faehigkeit);
    let groesse: i64 = z
        .db()
        .query_row("SELECT groesse FROM dateien WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .optional()?
        .ok_or(Fehler::NichtGefunden)?;
    let datei = tokio::fs::File::open(pfad(&z, &id))
        .await
        .map_err(|_| Fehler::NichtGefunden)?;
    let strom = tokio_util::io::ReaderStream::new(datei);
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (header::CONTENT_LENGTH, groesse.to_string()),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        Body::from_stream(strom),
    )
        .into_response())
}

async fn quittieren(
    State(z): State<Zustand>,
    _s: Sitzung,
    Pfad(datei): Pfad<String>,
    Eingabe(q): Eingabe<Herunterladen>,
) -> Result<Json<serde_json::Value>, Fehler> {
    let faehigkeit: [u8; 32] = aus_b64_fest(&datei).map_err(|_| Fehler::NichtGefunden)?;
    let leser = leser_lesen(&q.leser)?;
    let geloescht = abruf_erfassen(&z, &hash(&faehigkeit), &leser).await?;
    Ok(Json(json!({ "geloescht": geloescht })))
}

/// Records a verified download; deletes the blob once all expected readers have it.
async fn abruf_erfassen(z: &Zustand, id: &[u8; 32], leser: &[u8]) -> Result<bool, Fehler> {
    let fertig = {
        let conn = z.db();
        let n = conn.execute(
            "INSERT INTO datei_abrufe (datei, leser) SELECT id, ?2 FROM dateien WHERE id = ?1
             ON CONFLICT DO NOTHING",
            params![id, leser],
        )?;
        let vorhanden: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM dateien WHERE id = ?1)",
            [id],
            |r| r.get(0),
        )?;
        if n == 0 && !vorhanden {
            return Err(Fehler::NichtGefunden);
        }
        conn.execute(
            "DELETE FROM dateien WHERE id = ?1
             AND erwartet <= (SELECT COUNT(*) FROM datei_abrufe WHERE datei = ?1)",
            [id],
        )? == 1
    };
    if fertig {
        tokio::fs::remove_file(pfad(z, id)).await?;
    }
    Ok(fertig)
}
