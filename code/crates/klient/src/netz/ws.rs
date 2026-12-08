//! Relay WebSocket over tokio-tungstenite. Pings are answered by tungstenite while reading;
//! binary frames are ignored (the relay speaks JSON text only).

use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream};

use super::{Kanal, Zukunft};
use crate::fehler::{Ergebnis, KlientFehler};

/// Largest frame accepted from the server (relay `MAX_WS` plus headroom).
const MAX_RAHMEN: usize = 4 * 1024 * 1024;

struct Tungstenite(WebSocketStream<MaybeTlsStream<TcpStream>>);

pub(crate) async fn verbinden(
    url: &str,
    tls: Option<Arc<rustls::ClientConfig>>,
) -> Ergebnis<Box<dyn Kanal>> {
    let mut konfig = tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default();
    konfig.max_message_size = Some(MAX_RAHMEN);
    konfig.max_frame_size = Some(MAX_RAHMEN);
    let verbinden = tokio_tungstenite::connect_async_tls_with_config(
        url,
        Some(konfig),
        false,
        tls.map(Connector::Rustls),
    );
    let (ws, _) = tokio::time::timeout(Duration::from_secs(15), verbinden)
        .await
        .map_err(|_| KlientFehler::netzwerk())?
        .map_err(|_| KlientFehler::netzwerk())?;
    Ok(Box::new(Tungstenite(ws)))
}

impl Kanal for Tungstenite {
    fn senden(&mut self, text: String) -> Zukunft<'_, Ergebnis<()>> {
        Box::pin(async move {
            self.0
                .send(Message::text(text))
                .await
                .map_err(|_| KlientFehler::netzwerk())
        })
    }

    fn empfangen(&mut self) -> Zukunft<'_, Option<String>> {
        Box::pin(async move {
            loop {
                match self.0.next().await? {
                    Ok(Message::Text(t)) => return Some(t.as_str().to_owned()),
                    Ok(Message::Close(_)) | Err(_) => return None,
                    Ok(_) => {
                        // Ping/pong/binary: tungstenite queued the pong; flush it.
                        if self.0.flush().await.is_err() {
                            return None;
                        }
                    }
                }
            }
        })
    }
}
