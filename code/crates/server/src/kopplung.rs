//! Relay channel for device linking (BA-09, R-11). Memory only, single use, 10 minutes.
//!
//! - `PUT /api/kopplung/{kanal}` (session of an existing device): stores the sealed linking
//!   package (opaque envelope, ≤ 2 MiB) for the 16-byte random channel id from the QR code.
//! - `GET /api/kopplung/{kanal}` (no session – the new device has no account yet): returns the
//!   package once and deletes it; `204 No Content` while nothing is there (the client polls,
//!   an empty channel is the normal case, not an error).
//!
//! The server cannot read the package (HPKE to the QR's ephemeral X-Wing key) and learns only
//! that some device of the account answered some channel.

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::put;

use crate::begrenzung::{ClientIp, grenze};
use crate::konto::Sitzung;
use crate::{Fehler, Kopplungspaket, Pfad, Zustand, aus_b64_fest};

/// Lifetime of a stored package.
pub const KOPPLUNG_SEKUNDEN: u64 = 600;
/// Maximum package size (account, credential, snapshot of contacts/groups/settings, padded).
pub const MAX_PAKET: usize = 2 * 1024 * 1024;
/// Maximum number of open channels (memory bound).
const MAX_KANAELE: usize = 1000;
/// All stored packages together (PB-05): bounds memory to 64 MiB.
pub const MAX_BYTES_GESAMT: usize = 64 * 1024 * 1024;
/// Open channels per account (PB-05): linking is one device at a time, one retry.
pub const MAX_KANAELE_KONTO: usize = 2;

pub fn routen() -> Router<Zustand> {
    Router::new().route(
        "/api/kopplung/{kanal}",
        put(ablegen)
            .get(abholen)
            .layer(DefaultBodyLimit::max(MAX_PAKET + 1024)),
    )
}

async fn ablegen(
    State(z): State<Zustand>,
    s: Sitzung,
    Pfad(kanal): Pfad<String>,
    paket: Bytes,
) -> Result<StatusCode, Fehler> {
    let jetzt = z.jetzt();
    z.begrenzer
        .zaehlen(s.schluessel("kopplung"), grenze::KOPPLUNG_ABLEGEN, jetzt)?;
    let kanal: [u8; 16] = aus_b64_fest(&kanal)?;
    if paket.is_empty() {
        return Err(Fehler::Ungueltig("paket"));
    }
    if paket.len() > MAX_PAKET {
        return Err(Fehler::ZuGross);
    }
    let mut offen = z.kopplungen.lock().unwrap_or_else(|e| e.into_inner());
    offen.retain(|_, k| k.ablauf > jetzt);
    if offen.contains_key(&kanal) {
        return Err(Fehler::Grenze("kanal_belegt"));
    }
    let eigene = offen.values().filter(|k| k.konto == s.konto).count();
    let bytes: usize = offen.values().map(|k| k.paket.len()).sum();
    if offen.len() >= MAX_KANAELE
        || eigene >= MAX_KANAELE_KONTO
        || bytes + paket.len() > MAX_BYTES_GESAMT
    {
        return Err(Fehler::ZuViele);
    }
    offen.insert(
        kanal,
        Kopplungspaket {
            ablauf: jetzt + KOPPLUNG_SEKUNDEN,
            konto: s.konto,
            paket: paket.to_vec(),
        },
    );
    Ok(StatusCode::NO_CONTENT)
}

async fn abholen(
    State(z): State<Zustand>,
    ip: ClientIp,
    Pfad(kanal): Pfad<String>,
) -> Result<Response, Fehler> {
    let jetzt = z.jetzt();
    ip.zaehlen(
        &z.begrenzer,
        "kopplung",
        Some(kanal.as_bytes()),
        grenze::KOPPLUNG_ABHOLEN,
        jetzt,
    )?;
    let kanal: [u8; 16] = aus_b64_fest(&kanal)?;
    let mut offen = z.kopplungen.lock().unwrap_or_else(|e| e.into_inner());
    match offen.remove(&kanal) {
        Some(k) if k.ablauf > jetzt => Ok(k.paket.into_response()),
        _ => Ok(StatusCode::NO_CONTENT.into_response()),
    }
}
