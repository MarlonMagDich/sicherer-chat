//! Network access behind the [`Transport`] trait (port of `api.ts` `roh`/`binaer` and the socket
//! part of `verbindung.ts`). The default transport is direct HTTPS/WSS (reqwest and
//! tokio-tungstenite over rustls, OS trust store); Tor (Arti, BA-20) is another implementation.
//! Requests carry no cookies and no client identification beyond the bearer token.

use std::future::Future;
use std::pin::Pin;

use crate::fehler::Ergebnis;

pub mod http;
pub mod tor;
pub mod wahl;
pub mod ws;

pub use http::Direkt;
pub use tor::{Tor, TorPhase, TorStatus, TorTexte, tor_texte};
pub use wahl::Wahl;

/// Boxed future returned by transport methods (object-safe async trait).
pub type Zukunft<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// HTTP method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Methode {
    Get,
    Post,
    Put,
    Delete,
}

/// One HTTP request against the chat server (`pfad` starts with `/api/`).
#[derive(Debug, Clone)]
pub struct Anfrage {
    pub methode: Methode,
    pub pfad: String,
    /// Bearer session token.
    pub sitzung: Option<String>,
    /// Body and its content type.
    pub koerper: Option<(Vec<u8>, &'static str)>,
}

/// Status and body of a response (any status; errors are mapped by `api.rs`).
#[derive(Debug, Clone)]
pub struct Antwort {
    pub status: u16,
    pub koerper: Vec<u8>,
}

/// An open relay WebSocket: text frames in both directions.
pub trait Kanal: Send {
    fn senden(&mut self, text: String) -> Zukunft<'_, Ergebnis<()>>;
    /// Next text frame; `None` when the socket closed.
    fn empfangen(&mut self) -> Zukunft<'_, Option<String>>;
    /// Keep-alive (BA-20): sends a WebSocket ping; the pong counts as a received frame.
    fn pingen(&mut self) -> Zukunft<'_, Ergebnis<()>> {
        Box::pin(async { Ok(()) })
    }
    /// Time since the last frame of any kind arrived (a dead Tor circuit sends nothing and may
    /// never close the stream).
    fn still_seit(&self) -> std::time::Duration {
        std::time::Duration::ZERO
    }
}

/// How the core reaches the server.
pub trait Transport: Send + Sync {
    /// Sends one request; network failures → `KlientFehler::Netzwerk`.
    fn senden(&self, a: Anfrage) -> Zukunft<'_, Ergebnis<Antwort>>;
    /// Opens the relay WebSocket at `pfad` (`/api/ws`).
    fn kanal(&self, pfad: &str) -> Zukunft<'_, Ergebnis<Box<dyn Kanal>>>;
}
