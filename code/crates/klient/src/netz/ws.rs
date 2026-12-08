//! Relay WebSocket over tokio-tungstenite. Pings are answered by tungstenite while reading;
//! binary frames are ignored (the relay speaks JSON text only).

use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream};

use super::{Kanal, Zukunft};
use crate::fehler::{Ergebnis, KlientFehler};

/// Largest frame accepted from the server (relay `MAX_WS` plus headroom).
const MAX_RAHMEN: usize = 4 * 1024 * 1024;

struct Tungstenite<S> {
    ws: WebSocketStream<S>,
    /// Last frame of any kind (text, ping, pong) from the server.
    letzte: std::time::Instant,
}

impl<S> Tungstenite<S> {
    fn neu(ws: WebSocketStream<S>) -> Self {
        Self {
            ws,
            letzte: std::time::Instant::now(),
        }
    }
}

fn konfig() -> WebSocketConfig {
    let mut konfig = WebSocketConfig::default();
    konfig.max_message_size = Some(MAX_RAHMEN);
    konfig.max_frame_size = Some(MAX_RAHMEN);
    konfig
}

pub(crate) async fn verbinden(
    url: &str,
    tls: Option<Arc<rustls::ClientConfig>>,
) -> Ergebnis<Box<dyn Kanal>> {
    let verbinden = tokio_tungstenite::connect_async_tls_with_config(
        url,
        Some(konfig()),
        false,
        tls.map(Connector::Rustls),
    );
    let (ws, _) = tokio::time::timeout(Duration::from_secs(15), verbinden)
        .await
        .map_err(|_| KlientFehler::netzwerk())?
        .map_err(|_| KlientFehler::netzwerk())?;
    let ws: WebSocketStream<MaybeTlsStream<TcpStream>> = ws;
    Ok(Box::new(Tungstenite::neu(ws)))
}

/// WebSocket handshake over an already open stream (Tor, BA-20); `url` is `ws://host/path`.
pub(crate) async fn ueber<S>(
    url: &str,
    strom: S,
    fehler: fn() -> KlientFehler,
) -> Ergebnis<Box<dyn Kanal>>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let verbinden = tokio_tungstenite::client_async_with_config(url, strom, Some(konfig()));
    let (ws, _) = tokio::time::timeout(Duration::from_secs(30), verbinden)
        .await
        .map_err(|_| fehler())?
        .map_err(|_| fehler())?;
    Ok(Box::new(Tungstenite::neu(ws)))
}

impl<S: AsyncRead + AsyncWrite + Unpin + Send> Kanal for Tungstenite<S> {
    fn senden(&mut self, text: String) -> Zukunft<'_, Ergebnis<()>> {
        Box::pin(async move {
            self.ws
                .send(Message::text(text))
                .await
                .map_err(|_| KlientFehler::netzwerk())
        })
    }

    fn empfangen(&mut self) -> Zukunft<'_, Option<String>> {
        Box::pin(async move {
            loop {
                let f = self.ws.next().await?;
                self.letzte = std::time::Instant::now();
                match f {
                    Ok(Message::Text(t)) => return Some(t.as_str().to_owned()),
                    Ok(Message::Close(_)) | Err(_) => return None,
                    Ok(_) => {
                        // Ping/pong/binary: tungstenite queued the pong; flush it.
                        if self.ws.flush().await.is_err() {
                            return None;
                        }
                    }
                }
            }
        })
    }

    fn pingen(&mut self) -> Zukunft<'_, Ergebnis<()>> {
        Box::pin(async move {
            self.ws
                .send(Message::Ping(Default::default()))
                .await
                .map_err(|_| KlientFehler::netzwerk())
        })
    }

    fn still_seit(&self) -> Duration {
        self.letzte.elapsed()
    }
}
