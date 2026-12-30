//! Mailbox relay over WebSocket `/api/ws` (MLS delivery service).
//!
//! JSON text frames, binary values base64url. Every request may carry an `id` that the reply
//! echoes. The first request must be `anmelden`. Deposits carry no sender identity and the
//! server stores none; items are opaque padded ciphertext.
//!
//! Connection limits (PB-07): `anmelden` within 10 s, frames before it ≤ 4 KiB, otherwise the
//! socket is closed; server pings every 30 s, a connection silent for 75 s is closed; at most
//! 64 sockets per IPv4 address / IPv6 /64 (429 before the upgrade) and 16 logged-in sockets per
//! device (`anmelden` → `zu_viele_anfragen`).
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
//!   Optional `still: true`: no new message for the recipient, so no push (FE-09); commits
//!   never push.
//! - `abholen {ziel, …, leser?, ab?}` → `eintraege [{seq, epoche?, commit?, daten}], mehr`;
//!   items with `seq > ab` (default: the reader's cursor); group: + mailbox `epoche` and
//!   `zugestellt_bis` (all items up to it are gone). Subscribes to `neu` pushes.
//! - `quittieren {ziel, …, leser?, bis}`: moves the reader's cursor; an item is deleted as soon
//!   as `erwartet` distinct readers have acknowledged it (group: then a `neu` push).
//! - `tippt {ziel: "gruppe", postfach, token, daten}` (AE-23, BA-33): ephemeral typing signal.
//!   Token-checked, ~1 per 3 s per device and mailbox (`grenze::TIPPT`), then handed to the
//!   other connections that fetched this mailbox as `{"typ": "tippt", "ziel": "gruppe",
//!   postfach, daten}`. Never written to the database, never pushed, nothing logged; offline
//!   devices simply miss it.
//!
//! Readers: device and request mailboxes use the device itself; group readers send a random
//! per-device `leser` id (16–32 bytes) so acknowledgements are counted once per device without
//! the server learning who reads.

use std::collections::HashSet;

use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message, Utf8Bytes, WebSocket, WebSocketUpgrade};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;
use tokio::time::Instant;

use crate::befehle::{Befehl, ausfuehren};
use crate::begrenzung::ClientIp;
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

/// Largest request before `anmelden` succeeded (PB-07); a bigger one closes the connection.
pub const MAX_VOR_ANMELDUNG: usize = 4 * 1024;
/// Open WebSockets per IPv4 address / IPv6 /64 (PB-07; generous for shared NAT).
pub const MAX_WS_PRAEFIX: u32 = 64;
/// Open WebSockets over the onion path (BA-20): all Tor users share the block `onion`; each
/// device stays at `MAX_WS_GERAET` after login, `MAX_WS_GESAMT` still bounds everything.
pub const MAX_WS_ONION: u32 = MAX_WS_GESAMT / 2;
/// Open WebSockets in total (PB-07).
pub const MAX_WS_GESAMT: u32 = 10_000;
/// Logged-in WebSockets per device (PB-07; tabs and reconnects overlapping briefly).
pub const MAX_WS_GERAET: u32 = 16;

pub fn routen() -> Router<Zustand> {
    Router::new().route("/api/ws", get(ws))
}

async fn ws(
    State(z): State<Zustand>,
    ip: ClientIp,
    kopf: axum::http::HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    if !crate::statisch::herkunft_erlaubt(&kopf) {
        return axum::http::StatusCode::FORBIDDEN.into_response();
    }
    let max = if ip.ist_onion() {
        MAX_WS_ONION
    } else {
        MAX_WS_PRAEFIX
    };
    let Some(platz) = Platz::belegen(&z, ip.praefix(), max) else {
        return Fehler::ZuViele.into_response();
    };
    upgrade
        .max_message_size(MAX_WS)
        .max_frame_size(MAX_WS)
        .on_upgrade(move |socket| verbindung(z, socket, platz))
}

/// One counted WebSocket of an address block; released on drop.
struct Platz {
    z: Zustand,
    praefix: String,
}

impl Platz {
    fn belegen(z: &Zustand, praefix: String, max: u32) -> Option<Self> {
        let mut m = z.ws_verbindungen.lock().unwrap_or_else(|e| e.into_inner());
        let gesamt: u32 = m.values().sum();
        let n = m.entry(praefix.clone()).or_default();
        if *n >= max || gesamt >= MAX_WS_GESAMT {
            if *n == 0 {
                m.remove(&praefix);
            }
            return None;
        }
        *n += 1;
        Some(Self {
            z: z.clone(),
            praefix,
        })
    }
}

impl Drop for Platz {
    fn drop(&mut self) {
        let mut m = self
            .z
            .ws_verbindungen
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(n) = m.get_mut(&self.praefix) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                m.remove(&self.praefix);
            }
        }
    }
}

/// One mailbox from a reader's point of view.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Postfach {
    pub art: i64,
    pub schluessel: Vec<u8>,
}

/// One ephemeral typing signal (AE-23): relayed to the other online subscribers of the group
/// mailbox, never stored, never pushed.
#[derive(Clone, Debug)]
pub struct Fluechtig {
    pub postfach: Postfach,
    /// The opaque MLS message, base64url as received.
    pub daten: std::sync::Arc<str>,
    /// Sending connection (not echoed back to it).
    pub von: u64,
}

/// Largest `tippt` ciphertext: smallest padding bucket plus MLS framing and signature.
pub const MAX_TIPPT: usize = 16 * 1024;

static NAECHSTE_VERBINDUNG: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub(crate) struct Verbindung {
    pub(crate) sitzung: Option<String>,
    pub(crate) abos: HashSet<Postfach>,
    /// Logged-in device is online: no push wake-ups meanwhile (BA-09).
    pub(crate) anwesend: Option<push::Anwesenheit>,
    /// Number of this connection (echo suppression of `tippt`).
    pub(crate) nummer: u64,
}

impl Verbindung {
    fn neu(sitzung: Option<String>) -> Self {
        Self {
            sitzung,
            abos: HashSet::new(),
            anwesend: None,
            nummer: NAECHSTE_VERBINDUNG.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        }
    }
}

async fn verbindung(z: Zustand, socket: WebSocket, _platz: Platz) {
    let (mut senden, mut empfangen) = socket.split();
    let mut neu = z.neu.subscribe();
    let mut fluechtig = z.fluechtig.subscribe();
    let mut v = Verbindung::neu(None);
    // PB-07: login deadline, pings and an idle timeout (any frame, pongs included, counts).
    let frist = Instant::now() + z.konfig.ws_anmeldefrist;
    let ruhe = z.konfig.ws_ping * 5 / 2;
    let mut zuletzt = Instant::now();
    let mut ping = tokio::time::interval_at(Instant::now() + z.konfig.ws_ping, z.konfig.ws_ping);
    loop {
        let antwort = tokio::select! {
            m = empfangen.next() => {
                zuletzt = Instant::now();
                let angemeldet = v.sitzung.is_some();
                match m {
                    Some(Ok(Message::Text(t))) if angemeldet || t.len() <= MAX_VOR_ANMELDUNG => {
                        Some(bearbeiten(&z, &mut v, t.as_str()))
                    }
                    Some(Ok(Message::Binary(_))) if angemeldet => {
                        Some(Fehler::Ungueltig("text").json())
                    }
                    Some(Ok(Message::Text(_) | Message::Binary(_))) => break,
                    Some(Ok(_)) => None,
                    Some(Err(_)) | None => break,
                }
            },
            _ = tokio::time::sleep_until(frist), if v.sitzung.is_none() => break,
            _ = ping.tick() => {
                if zuletzt.elapsed() > ruhe
                    || senden.send(Message::Ping(Default::default())).await.is_err()
                {
                    break;
                }
                None
            },
            f = fluechtig.recv() => match f {
                Ok(f) if f.von != v.nummer && v.abos.contains(&f.postfach) => {
                    let gueltig = v
                        .sitzung
                        .as_deref()
                        .is_some_and(|t| Sitzung::pruefen(&z, t).is_ok());
                    if !gueltig {
                        break;
                    }
                    Some(json!({
                        "typ": "tippt",
                        "ziel": "gruppe",
                        "postfach": b64(&f.postfach.schluessel),
                        "daten": &*f.daten,
                    }))
                }
                // Missed typing signals are simply gone (they expire after 6 s anyway).
                Ok(_) | Err(RecvError::Lagged(_)) => None,
                Err(RecvError::Closed) => break,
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
    let mut v = Verbindung::neu(sitzung.map(str::to_string));
    bearbeiten(z, &mut v, text)
}
