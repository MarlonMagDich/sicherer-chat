//! Uniform API errors: `{"fehler": "<code>"}` with a fitting status. Codes are stable
//! identifiers for the client, which maps them to German UI texts.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

#[derive(Debug, PartialEq, Eq)]
pub enum Fehler {
    /// Malformed request (detail is a short code, never user data).
    Ungueltig(&'static str),
    /// Missing or invalid session.
    NichtAngemeldet,
    /// Unknown name, mailbox, token, file … – deliberately one code for all of them.
    NichtGefunden,
    /// Registration, login or code check failed (one code, no detail).
    Abgelehnt(&'static str),
    /// Username already taken.
    NameVergeben,
    /// Commit for an epoch that is no longer current; carries the mailbox's current epoch.
    EpocheVeraltet(i64),
    /// Limit reached (invites, stored key packages).
    Grenze(&'static str),
    /// Rate limit.
    ZuViele,
    /// Item or file too large.
    ZuGross,
    /// Login of a removed device that has a queued wipe command (base64, BA-21): `410` with
    /// `loeschbefehl`, so the device can verify it with its account keys and wipe itself.
    Entfernt(String),
    Intern,
}

impl Fehler {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Ungueltig(_) => "ungueltig",
            Self::NichtAngemeldet => "nicht_angemeldet",
            Self::NichtGefunden => "nicht_gefunden",
            Self::Abgelehnt(c) | Self::Grenze(c) => c,
            Self::NameVergeben => "name_vergeben",
            Self::EpocheVeraltet(_) => "epoche_veraltet",
            Self::ZuViele => "zu_viele_anfragen",
            Self::ZuGross => "zu_gross",
            Self::Entfernt(_) => "geraet_entfernt",
            Self::Intern => "intern",
        }
    }

    pub fn status(&self) -> StatusCode {
        match self {
            Self::Ungueltig(_) => StatusCode::BAD_REQUEST,
            Self::NichtAngemeldet => StatusCode::UNAUTHORIZED,
            Self::NichtGefunden => StatusCode::NOT_FOUND,
            Self::Abgelehnt(_) => StatusCode::FORBIDDEN,
            Self::NameVergeben | Self::EpocheVeraltet(_) | Self::Grenze(_) => StatusCode::CONFLICT,
            Self::ZuViele => StatusCode::TOO_MANY_REQUESTS,
            Self::ZuGross => StatusCode::PAYLOAD_TOO_LARGE,
            Self::Entfernt(_) => StatusCode::GONE,
            Self::Intern => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    /// JSON body (also used for WebSocket replies).
    pub fn json(&self) -> serde_json::Value {
        match self {
            Self::EpocheVeraltet(e) => json!({ "fehler": self.code(), "epoche": e }),
            Self::Ungueltig(d) => json!({ "fehler": self.code(), "detail": d }),
            Self::Entfernt(b) => json!({ "fehler": self.code(), "loeschbefehl": b }),
            _ => json!({ "fehler": self.code() }),
        }
    }
}

impl From<rusqlite::Error> for Fehler {
    fn from(e: rusqlite::Error) -> Self {
        tracing::error!("database: {e}");
        Self::Intern
    }
}

impl From<std::io::Error> for Fehler {
    fn from(e: std::io::Error) -> Self {
        tracing::error!("io: {e}");
        Self::Intern
    }
}

impl IntoResponse for Fehler {
    fn into_response(self) -> Response {
        (self.status(), Json(self.json())).into_response()
    }
}
