//! Relay WebSocket client (port of `web/src/lib/verbindung.ts`): `anmelden` first, then
//! requests with ids; replies resolve their request, everything else (`neu` pushes) goes to the
//! event channel. The connection is opened on demand by the next request; after a failure the
//! next attempt waits [`wartezeit`] (1 s doubling to 60 s, ±20 %). A keep-alive loop for pushes
//! comes with messaging (BA-19).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};
use tokio::sync::{Mutex, broadcast, mpsc, oneshot};

use crate::api::Api;
use crate::fehler::{Ergebnis, KlientFehler};
use crate::netz::Kanal;
use crate::sperre::Entsperrt;

/// Timeout of one relay request.
const ZEITLIMIT: Duration = Duration::from_secs(30);

/// Reconnect delay after `versuch` failures: 1 s doubling up to 60 s, ±20 % (`zufall` in 0..1).
pub fn wartezeit(versuch: u32, zufall: f64) -> Duration {
    let basis = (1000u64 << versuch.min(6)).min(60_000) as f64;
    Duration::from_millis((basis * (0.8 + 0.4 * zufall)).round() as u64)
}

fn zufall01() -> f64 {
    let mut b = [0u8; 4];
    let _ = getrandom::fill(&mut b);
    f64::from(u32::from_le_bytes(b)) / f64::from(u32::MAX)
}

type Auftrag = (Value, oneshot::Sender<Ergebnis<Value>>);

struct Verbindung {
    tx: mpsc::UnboundedSender<Auftrag>,
    aufgabe: tokio::task::JoinHandle<()>,
}

#[derive(Default)]
struct Zustand {
    verbindung: Option<Verbindung>,
    versuch: u32,
    nicht_vor: Option<Instant>,
}

/// Relay connection of the unlocked account.
pub struct Relais {
    zustand: Mutex<Zustand>,
    ereignisse: broadcast::Sender<Value>,
}

impl Default for Relais {
    fn default() -> Self {
        Self {
            zustand: Mutex::new(Zustand::default()),
            ereignisse: broadcast::channel(256).0,
        }
    }
}

impl Relais {
    /// Server pushes (`{"typ": "neu", …}`) and `{"typ": "getrennt"}`.
    pub fn ereignisse(&self) -> broadcast::Receiver<Value> {
        self.ereignisse.subscribe()
    }

    /// Sends request `typ` with `felder` and returns the reply (`ok: true`); a reply with
    /// `ok: false` becomes the server error of its `fehler` code.
    pub async fn anfrage(
        &self,
        api: &Api,
        e: &mut Entsperrt,
        typ: &str,
        felder: Value,
    ) -> Ergebnis<Value> {
        let mut nachricht = match felder {
            Value::Object(m) => m,
            Value::Null => Map::new(),
            _ => return Err(KlientFehler::intern("relais felder")),
        };
        nachricht.insert("typ".into(), json!(typ));
        let nachricht = Value::Object(nachricht);
        let tx = self.verbunden(api, e).await?;
        let (ok, rx) = oneshot::channel();
        if tx.send((nachricht, ok)).is_err() {
            self.trennen().await;
            return Err(KlientFehler::netzwerk());
        }
        match tokio::time::timeout(ZEITLIMIT, rx).await {
            Ok(Ok(r)) => r,
            _ => {
                self.trennen().await;
                Err(KlientFehler::netzwerk())
            }
        }
    }

    /// Closes the connection (lock, logout).
    pub async fn trennen(&self) {
        if let Some(v) = self.zustand.lock().await.verbindung.take() {
            v.aufgabe.abort();
        }
    }

    async fn verbunden(
        &self,
        api: &Api,
        e: &mut Entsperrt,
    ) -> Ergebnis<mpsc::UnboundedSender<Auftrag>> {
        let mut z = self.zustand.lock().await;
        if let Some(v) = &z.verbindung {
            if !v.tx.is_closed() {
                return Ok(v.tx.clone());
            }
            z.verbindung = None;
        }
        if z.nicht_vor.is_some_and(|t| Instant::now() < t) {
            return Err(KlientFehler::netzwerk());
        }
        match self.oeffnen(api, e).await {
            Ok(v) => {
                z.versuch = 0;
                z.nicht_vor = None;
                let tx = v.tx.clone();
                z.verbindung = Some(v);
                Ok(tx)
            }
            Err(f) => {
                if matches!(f, KlientFehler::Netzwerk { .. }) {
                    z.nicht_vor = Some(Instant::now() + wartezeit(z.versuch, zufall01()));
                    z.versuch = z.versuch.saturating_add(1);
                }
                Err(f)
            }
        }
    }

    /// Opens the socket and logs in (once more with a fresh session after `nicht_angemeldet`).
    async fn oeffnen(&self, api: &Api, e: &mut Entsperrt) -> Ergebnis<Verbindung> {
        if e.server.token().is_none() {
            crate::sitzung::anmelden(api, e).await?;
        }
        let mut kanal = api.transport().kanal("/api/ws").await?;
        match Self::anmelden(kanal.as_mut(), e.server.token()).await {
            Err(f) if f.code() == Some("nicht_angemeldet") => {
                crate::sitzung::anmelden(api, e).await?;
                kanal = api.transport().kanal("/api/ws").await?;
                Self::anmelden(kanal.as_mut(), e.server.token()).await?;
            }
            r => r?,
        }
        let (tx, rx) = mpsc::unbounded_channel();
        let aufgabe = tokio::spawn(schleife(kanal, rx, self.ereignisse.clone()));
        Ok(Verbindung { tx, aufgabe })
    }

    async fn anmelden(kanal: &mut dyn Kanal, token: Option<&str>) -> Ergebnis<()> {
        kanal
            .senden(json!({ "id": 0, "typ": "anmelden", "sitzung": token }).to_string())
            .await?;
        let antwort = tokio::time::timeout(Duration::from_secs(10), kanal.empfangen())
            .await
            .map_err(|_| KlientFehler::netzwerk())?
            .ok_or_else(KlientFehler::netzwerk)?;
        let v: Value = serde_json::from_str(&antwort).map_err(|_| KlientFehler::netzwerk())?;
        if v.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(())
        } else {
            Err(KlientFehler::server(
                v.get("fehler")
                    .and_then(Value::as_str)
                    .unwrap_or("anmeldung_fehlgeschlagen"),
            ))
        }
    }
}

async fn schleife(
    mut kanal: Box<dyn Kanal>,
    mut rx: mpsc::UnboundedReceiver<Auftrag>,
    ereignisse: broadcast::Sender<Value>,
) {
    let mut offen: HashMap<u64, oneshot::Sender<Ergebnis<Value>>> = HashMap::new();
    let mut naechste: u64 = 1;
    loop {
        tokio::select! {
            eingang = kanal.empfangen() => {
                let Some(text) = eingang else { break };
                let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
                match v.get("id").and_then(Value::as_u64).and_then(|id| offen.remove(&id)) {
                    Some(o) => {
                        let r = if v.get("ok").and_then(Value::as_bool) == Some(true) {
                            Ok(v)
                        } else {
                            Err(KlientFehler::server(v.get("fehler").and_then(Value::as_str).unwrap_or("intern")))
                        };
                        let _ = o.send(r);
                    }
                    None => {
                        let _ = ereignisse.send(v);
                    }
                }
            }
            auftrag = rx.recv() => {
                let Some((mut v, o)) = auftrag else { break };
                let id = naechste;
                naechste += 1;
                v["id"] = json!(id);
                if kanal.senden(v.to_string()).await.is_err() {
                    let _ = o.send(Err(KlientFehler::netzwerk()));
                    break;
                }
                offen.insert(id, o);
            }
        }
    }
    for (_, o) in offen.drain() {
        let _ = o.send(Err(KlientFehler::netzwerk()));
    }
    let _ = ereignisse.send(json!({ "typ": "getrennt" }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wartezeiten() {
        assert_eq!(wartezeit(0, 0.5), Duration::from_millis(1000));
        assert_eq!(wartezeit(3, 0.5), Duration::from_millis(8000));
        assert_eq!(wartezeit(6, 0.5), Duration::from_millis(60_000));
        assert_eq!(wartezeit(20, 0.5), Duration::from_millis(60_000));
        assert_eq!(wartezeit(0, 0.0), Duration::from_millis(800));
        assert_eq!(wartezeit(0, 1.0), Duration::from_millis(1200));
    }
}
