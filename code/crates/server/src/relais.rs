//! Mailbox relay over WebSocket `/api/ws` (MLS delivery service).
//!
//! JSON text frames, binary values base64url. Every request may carry an `id` that the reply
//! echoes. The first request must be `anmelden`. Deposits carry no sender identity and the
//! server stores none; items are opaque padded ciphertext.
//!
//! Mailboxes (`ziel`):
//! - `gruppe`: `postfach` (32-byte random id) + delivery `token`; deposit/fetch/ack need the
//!   token. Ordering of commits: see `ordnung.rs`.
//! - `geraet`: device inbox. Deposit by its public address `postfach` = SHA-256(inbox token)
//!   (from the directory); fetch/ack by the owning device with the inbox `token` itself.
//! - `anfrage`: contact-request mailbox of an account. Deposit by exact `name`; fetch/ack by
//!   any device of the account.
//!
//! Requests (`typ`):
//! - `anmelden {sitzung}`
//! - `gruppe_anlegen {postfach, token, epoche}`
//! - `gruppe_loeschen {postfach, token}`: deletes the group mailbox with all its items (contact
//!   deleted); any member holding a token may do it, as it could also flood the mailbox.
//! - `einwerfen {ziel, …, daten}`; group: `epoche, commit, erwartet, neuer_token?` → `seq`
//!   (+ new `epoche` for commits) or `epoche_veraltet` with the current `epoche`
//! - `abholen {ziel, …, leser?, ab?}` → `eintraege [{seq, epoche?, commit?, daten}], mehr`;
//!   items with `seq > ab` (default: the reader's cursor); group: + mailbox `epoche` and
//!   `zugestellt_bis` (all items up to it are gone). Subscribes to `neu` pushes.
//! - `quittieren {ziel, …, leser?, bis}`: moves the reader's cursor; an item is deleted as soon
//!   as `erwartet` distinct readers have acknowledged it (group: then a `neu` push).
//!
//! Readers: device and request mailboxes use the device itself; group readers send a random
//! per-device `leser` id (16–32 bytes) so acknowledgements are counted once per device without
//! the server learning who reads.

use std::collections::HashSet;

use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message, Utf8Bytes, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use axum::routing::get;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;

use crate::befehle::{Befehl, ausfuehren};
use crate::db::art;
use crate::konto::Sitzung;
use crate::{Fehler, Zustand, b64, push};

/// Application messages: largest padding bucket (256 KiB) plus MLS framing overhead.
pub const MAX_ANWENDUNG: usize = 256 * 1024 + 4 * 1024;
/// Commits, Welcome envelopes and contact requests (ratchet trees of large groups).
pub const MAX_STEUERUNG: usize = 2 * 1024 * 1024;
/// Contact requests (PB-06): an envelope with the Welcome of a new 1:1 chat (≤ 2 × 10 device
/// leaves, ~8 KB each) fits the 256 KiB bucket; one more bucket as headroom.
pub const MAX_ANFRAGE: usize = 512 * 1024 + 4 * 1024;
/// Max WebSocket message: base64 of the largest item plus JSON.
pub const MAX_WS: usize = MAX_STEUERUNG * 4 / 3 + 64 * 1024;

pub fn routen() -> Router<Zustand> {
    Router::new().route("/api/ws", get(ws))
}

async fn ws(State(z): State<Zustand>, upgrade: WebSocketUpgrade) -> Response {
    upgrade
        .max_message_size(MAX_WS)
        .max_frame_size(MAX_WS)
        .on_upgrade(move |socket| verbindung(z, socket))
}

/// One mailbox from a reader's point of view.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Postfach {
    pub art: i64,
    pub schluessel: Vec<u8>,
}

pub(crate) struct Verbindung {
    pub(crate) sitzung: Option<String>,
    pub(crate) abos: HashSet<Postfach>,
    /// Logged-in device is online: no push wake-ups meanwhile (BA-09).
    pub(crate) anwesend: Option<push::Anwesenheit>,
}

async fn verbindung(z: Zustand, socket: WebSocket) {
    let (mut senden, mut empfangen) = socket.split();
    let mut neu = z.neu.subscribe();
    let mut v = Verbindung {
        sitzung: None,
        abos: HashSet::new(),
        anwesend: None,
    };
    loop {
        let antwort = tokio::select! {
            m = empfangen.next() => match m {
                Some(Ok(Message::Text(t))) => Some(bearbeiten(&z, &mut v, t.as_str())),
                Some(Ok(Message::Binary(_))) => Some(Fehler::Ungueltig("text").json()),
                Some(Ok(_)) => None,
                Some(Err(_)) | None => break,
            },
            n = neu.recv() => match n {
                Ok(p) if v.abos.contains(&p) => {
                    // A removed device or ended session gets no further hints (BA-09).
                    let gueltig = v
                        .sitzung
                        .as_deref()
                        .is_some_and(|t| Sitzung::pruefen(&z, t).is_ok());
                    if !gueltig {
                        break;
                    }
                    Some(hinweis(&p))
                }
                Ok(_) => None,
                // Missed notifications: tell the client to re-check every subscription.
                Err(RecvError::Lagged(_)) => {
                    let alle: Vec<Postfach> = v.abos.iter().cloned().collect();
                    for p in &alle {
                        if senden.send(text(hinweis(p))).await.is_err() {
                            return;
                        }
                    }
                    None
                }
                Err(RecvError::Closed) => break,
            },
        };
        if let Some(a) = antwort
            && senden.send(text(a)).await.is_err()
        {
            break;
        }
    }
}

fn text(v: Value) -> Message {
    Message::Text(Utf8Bytes::from(v.to_string()))
}

fn hinweis(p: &Postfach) -> Value {
    match p.art {
        art::GRUPPE => json!({ "typ": "neu", "ziel": "gruppe", "postfach": b64(&p.schluessel) }),
        art::GERAET => json!({ "typ": "neu", "ziel": "geraet" }),
        _ => json!({ "typ": "neu", "ziel": "anfrage" }),
    }
}

fn bearbeiten(z: &Zustand, v: &mut Verbindung, text: &str) -> Value {
    let befehl: Befehl = match serde_json::from_str(text) {
        Ok(b) => b,
        Err(_) => return Fehler::Ungueltig("json").json(),
    };
    let id = befehl.id.clone();
    let mut antwort = match ausfuehren(z, v, &befehl) {
        Ok(mut a) => {
            a["ok"] = json!(true);
            a
        }
        Err(f) => f.json(),
    };
    if let Some(id) = id {
        antwort["id"] = id;
    }
    antwort
}

/// One text command as on a fresh connection, optionally already logged in (fuzzing, BA-13 T06).
pub fn befehl(z: &Zustand, sitzung: Option<&str>, text: &str) -> Value {
    let mut v = Verbindung {
        sitzung: sitzung.map(str::to_string),
        abos: HashSet::new(),
        anwesend: None,
    };
    bearbeiten(z, &mut v, text)
}
