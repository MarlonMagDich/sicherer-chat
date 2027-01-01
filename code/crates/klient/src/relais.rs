//! Relay WebSocket client (port of `web/src/lib/verbindung.ts`): `anmelden` first, then
//! requests with ids; replies resolve their request, everything else (`neu` pushes) goes to the
//! event channel. The connection is opened on demand by the next request; after a failure the
//! next attempt waits [`wartezeit`] (1 s doubling to 60 s, ±20 %). The socket pings every
//! [`LEBENSZEICHEN`] and counts as dead after [`TOT_NACH`] without a frame (BA-20, Tor).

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
/// Keep-alive ping interval of the relay socket (BA-20): keeps Tor circuits, NAT mappings and
/// proxies from idling out; the pong proves the path still works.
pub const LEBENSZEICHEN: Duration = Duration::from_secs(30);
/// No frame (not even a pong) for this long → the socket counts as dead.
pub const TOT_NACH: Duration = Duration::from_secs(75);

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
    /// Number of locks so far; a connect started before the last one is void.
    sperrungen: u64,
}

/// Relay connection of the unlocked account.
pub struct Relais {
    zustand: Mutex<Zustand>,
    ereignisse: broadcast::Sender<Value>,
    /// Test hook for `einwerfen` (see [`Stoerung`]).
    stoerung: std::sync::atomic::AtomicU8,
    /// Chats whose background outbox has a deposit in flight (reply pending, lock released):
    /// every other drain path leaves that chat's queue alone until it is booked (BA-33 R2).
    unterwegs: std::sync::Mutex<std::collections::HashSet<String>>,
    /// `einwerfen` requests started (tests).
    einwuerfe: std::sync::atomic::AtomicU64,
}

/// Test hook: how `einwerfen` requests behave (offline and stalled relay, BA-33).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stoerung {
    Keine = 0,
    /// Fails at once with a network error.
    Offline = 1,
    /// Waits until the hook changes, then fails with a network error.
    Haengt = 2,
    /// Opening the socket waits until the hook changes, then fails (BA-33 R4).
    VerbindungHaengt = 3,
    /// `abholen` requests behave like [`Stoerung::Haengt`] (BA-33 R4: stale-epoch recovery).
    AbholenHaengt = 4,
    /// `tippt` reaches the relay, but its reply is held until the hook changes.
    TipptAntwortHaengt = 5,
    /// `einwerfen` reaches the server, but its answer is lost (network error, AE-29).
    AntwortVerloren = 6,
    /// `abholen` without the account lock fails at once, the socket stays open (BA-41).
    AbholenScheitert = 7,
}

/// The reply to a request sent with [`Relais::abschicken`], awaited with [`Relais::antwort`].
pub struct Ausstehend {
    rx: oneshot::Receiver<Ergebnis<Value>>,
    /// The socket it was sent over.
    tx: mpsc::UnboundedSender<Auftrag>,
    haengt: bool,
}

impl Default for Relais {
    fn default() -> Self {
        Self {
            zustand: Mutex::new(Zustand::default()),
            ereignisse: broadcast::channel(256).0,
            stoerung: std::sync::atomic::AtomicU8::new(Stoerung::Keine as u8),
            unterwegs: Default::default(),
            einwuerfe: Default::default(),
        }
    }
}

impl Relais {
    /// Server pushes (`{"typ": "neu", …}`) and `{"typ": "getrennt"}`.
    pub fn ereignisse(&self) -> broadcast::Receiver<Value> {
        self.ereignisse.subscribe()
    }

    /// Whether the background loop has not taken every event yet.
    pub(crate) fn ereignisse_warten(&self) -> bool {
        !self.ereignisse.is_empty()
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
        let a = self.abschicken(api, e, typ, felder).await?;
        self.antwort(a).await
    }

    /// First half of [`Self::anfrage`]: connects if needed (needs the unlocked account) and
    /// sends the request. The reply is awaited with [`Self::antwort`], which needs no account
    /// state, so callers can release the account lock while the relay is slow (BA-33).
    pub async fn abschicken(
        &self,
        api: &Api,
        e: &mut Entsperrt,
        typ: &str,
        felder: Value,
    ) -> Ergebnis<Ausstehend> {
        self.abschicken_mit(Some((api, e)), typ, felder).await
    }

    /// As [`Self::abschicken`], but only over an open socket: never connects, so it never
    /// waits for the network. The background outbox uses it under the account lock and
    /// connects beforehand with [`Self::verbinden_ohne_konto`] (BA-33 R4).
    pub async fn abschicken_offen(&self, typ: &str, felder: Value) -> Ergebnis<Ausstehend> {
        self.abschicken_mit(None, typ, felder).await
    }

    async fn abschicken_mit(
        &self,
        api_e: Option<(&Api, &mut Entsperrt)>,
        typ: &str,
        felder: Value,
    ) -> Ergebnis<Ausstehend> {
        let mut nachricht = match felder {
            Value::Object(m) => m,
            Value::Null => Map::new(),
            _ => return Err(KlientFehler::intern("relais felder")),
        };
        if typ == "einwerfen" {
            self.einwuerfe
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        let s = self.stoerung.load(std::sync::atomic::Ordering::Relaxed);
        if typ == "einwerfen" && s == Stoerung::Offline as u8 {
            return Err(KlientFehler::netzwerk());
        }
        if typ == "abholen" && api_e.is_none() && s == Stoerung::AbholenScheitert as u8 {
            return Err(KlientFehler::netzwerk());
        }
        let haengt = (typ == "einwerfen" && s == Stoerung::Haengt as u8)
            || (typ == "abholen" && s == Stoerung::AbholenHaengt as u8);
        nachricht.insert("typ".into(), json!(typ));
        let nachricht = Value::Object(nachricht);
        let tx = match api_e {
            Some((api, e)) => self.verbunden(api, e).await?,
            None => self.offene().await?,
        };
        let (ok, rx) = oneshot::channel();
        if haengt {
            // Never handed to the socket: the hook stands in for a relay that does not answer.
            drop(ok);
            return Ok(Ausstehend { rx, tx, haengt });
        }
        if tx.send((nachricht, ok)).is_err() {
            self.trennen_von(&tx).await;
            return Err(KlientFehler::netzwerk());
        }
        if typ == "einwerfen" && s == Stoerung::AntwortVerloren as u8 {
            let _ = tokio::time::timeout(ZEITLIMIT, rx).await;
            return Err(KlientFehler::netzwerk());
        }
        let haengt = typ == "tippt" && s == Stoerung::TipptAntwortHaengt as u8;
        Ok(Ausstehend { rx, tx, haengt })
    }

    /// Second half of [`Self::anfrage`]: the reply, at most [`ZEITLIMIT`] later.
    pub async fn antwort(&self, a: Ausstehend) -> Ergebnis<Value> {
        if a.haengt {
            let _ = tokio::time::timeout(ZEITLIMIT, async {
                while matches!(
                    self.stoerung.load(std::sync::atomic::Ordering::Relaxed),
                    s if s == Stoerung::Haengt as u8
                        || s == Stoerung::AbholenHaengt as u8
                        || s == Stoerung::TipptAntwortHaengt as u8
                ) {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await;
            return Err(KlientFehler::netzwerk());
        }
        match tokio::time::timeout(ZEITLIMIT, a.rx).await {
            Ok(Ok(r)) => r,
            _ => {
                self.trennen_von(&a.tx).await;
                Err(KlientFehler::netzwerk())
            }
        }
    }

    /// Marks chat `gruppe` as having a background deposit in flight.
    pub fn ausgang_belegen(&self, gruppe: &str) {
        self.unterwegs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(gruppe.to_owned());
    }

    /// The in-flight deposit of `gruppe` is booked (or failed).
    pub fn ausgang_freigeben(&self, gruppe: &str) {
        self.unterwegs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(gruppe);
    }

    /// Whether the background outbox owns the queue of `gruppe` right now.
    pub fn ausgang_belegt(&self, gruppe: &str) -> bool {
        self.unterwegs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(gruppe)
    }

    /// Number of `einwerfen` requests started so far (tests).
    #[doc(hidden)]
    pub fn einwuerfe(&self) -> u64 {
        self.einwuerfe.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Sets the `einwerfen` test hook.
    #[doc(hidden)]
    pub fn stoeren(&self, s: Stoerung) {
        self.stoerung
            .store(s as u8, std::sync::atomic::Ordering::Relaxed);
    }

    /// Opens the socket if it is closed (respecting the reconnect delay), so server pushes
    /// arrive again (BA-20: foreground, after `getrennt`, push wake-up).
    pub async fn sicherstellen(&self, api: &Api, e: &mut Entsperrt) -> Ergebnis<()> {
        self.verbunden(api, e).await.map(|_| ())
    }

    /// Whether a socket is open now.
    pub async fn ist_verbunden(&self) -> bool {
        self.zustand
            .lock()
            .await
            .verbindung
            .as_ref()
            .is_some_and(|v| !v.tx.is_closed())
    }

    /// Closes the connection (lock, logout).
    pub async fn trennen(&self) {
        if let Some(v) = self.zustand.lock().await.verbindung.take() {
            v.aufgabe.abort();
        }
    }

    /// Closes the connection only if it is still the socket `tx`: a request that failed on an
    /// older socket must not take down the one opened since (FE-15).
    async fn trennen_von(&self, tx: &mpsc::UnboundedSender<Auftrag>) {
        let mut z = self.zustand.lock().await;
        if let Some(v) = z.verbindung.take_if(|v| v.tx.same_channel(tx)) {
            v.aufgabe.abort();
        }
    }

    /// Closes the connection for a lock, called once the account is closed: also voids every
    /// connect still under way without the account lock, which would otherwise leave an open
    /// socket on a locked device.
    pub async fn sperren(&self) {
        let mut z = self.zustand.lock().await;
        z.sperrungen += 1;
        if let Some(v) = z.verbindung.take() {
            v.aufgabe.abort();
        }
    }

    /// Number of locks so far, read before copying the token for [`Self::verbinden_ohne_konto`].
    pub async fn sperrungen(&self) -> u64 {
        self.zustand.lock().await.sperrungen
    }

    /// The open socket, or a network error (no connecting).
    async fn offene(&self) -> Ergebnis<mpsc::UnboundedSender<Auftrag>> {
        let z = self.zustand.lock().await;
        match &z.verbindung {
            Some(v) if !v.tx.is_closed() => Ok(v.tx.clone()),
            _ => Err(KlientFehler::netzwerk()),
        }
    }

    /// Opens the socket with a copied session `token`, without the account (BA-33 R4): the
    /// slow part (Tor, TLS, login round trip) runs while nobody holds the account lock or the
    /// relay state. `Ok(false)`: no or expired session, the caller logs in the usual way
    /// ([`Self::sicherstellen`] under the account lock). Respects the reconnect delay. A lock
    /// since `sperrungen` was read discards the new socket.
    pub async fn verbinden_ohne_konto(
        &self,
        api: &Api,
        token: Option<String>,
        sperrungen: u64,
    ) -> Ergebnis<bool> {
        {
            let z = self.zustand.lock().await;
            if z.verbindung.as_ref().is_some_and(|v| !v.tx.is_closed()) {
                return Ok(true);
            }
            if z.nicht_vor.is_some_and(|t| Instant::now() < t) {
                return Err(KlientFehler::netzwerk());
            }
        }
        let Some(token) = token else {
            return Ok(false);
        };
        let ergebnis = async {
            self.verbindung_abwarten().await?;
            let mut kanal = api.transport().kanal("/api/ws").await?;
            Self::anmelden(kanal.as_mut(), Some(&token)).await?;
            Ok::<_, KlientFehler>(kanal)
        }
        .await;
        let mut z = self.zustand.lock().await;
        if z.sperrungen != sperrungen {
            return Err(KlientFehler::netzwerk());
        }
        match ergebnis {
            Ok(kanal) => {
                z.versuch = 0;
                z.nicht_vor = None;
                if z.verbindung.as_ref().is_some_and(|v| !v.tx.is_closed()) {
                    // Someone else connected meanwhile: keep theirs.
                    return Ok(true);
                }
                let (tx, rx) = mpsc::unbounded_channel();
                let aufgabe = tokio::spawn(schleife(kanal, rx, self.ereignisse.clone()));
                z.verbindung = Some(Verbindung { tx, aufgabe });
                Ok(true)
            }
            Err(f) if f.code() == Some("nicht_angemeldet") => Ok(false),
            Err(f) => {
                if matches!(f, KlientFehler::Netzwerk { .. }) {
                    z.nicht_vor = Some(Instant::now() + wartezeit(z.versuch, zufall01()));
                    z.versuch = z.versuch.saturating_add(1);
                }
                Err(f)
            }
        }
    }

    /// Test hook [`Stoerung::VerbindungHaengt`]: waits until it changes, then fails.
    async fn verbindung_abwarten(&self) -> Ergebnis<()> {
        let haengt = || {
            self.stoerung.load(std::sync::atomic::Ordering::Relaxed)
                == Stoerung::VerbindungHaengt as u8
        };
        if !haengt() {
            return Ok(());
        }
        while haengt() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Err(KlientFehler::netzwerk())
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
        match api.bis_halt(self.oeffnen(api, e)).await {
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
        self.verbindung_abwarten().await?;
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
    let mut takt = tokio::time::interval(LEBENSZEICHEN);
    takt.tick().await;
    loop {
        tokio::select! {
            _ = takt.tick() => {
                // BA-20: a dead Tor circuit (or NAT mapping) may never close the stream; no
                // frame for TOT_NACH means the socket is gone, so reconnect instead of waiting.
                if kanal.still_seit() >= TOT_NACH || kanal.pingen().await.is_err() {
                    break;
                }
            }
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
    use crate::netz::Zukunft;

    /// A socket whose peer went silent (dead Tor circuit): never a frame, never closed.
    struct Stumm {
        start: tokio::time::Instant,
        pings: std::sync::Arc<std::sync::atomic::AtomicU32>,
    }

    impl Kanal for Stumm {
        fn senden(&mut self, _: String) -> Zukunft<'_, Ergebnis<()>> {
            Box::pin(async { Ok(()) })
        }
        fn empfangen(&mut self) -> Zukunft<'_, Option<String>> {
            Box::pin(std::future::pending())
        }
        fn pingen(&mut self) -> Zukunft<'_, Ergebnis<()>> {
            self.pings.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Box::pin(async { Ok(()) })
        }
        fn still_seit(&self) -> Duration {
            self.start.elapsed()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn stummer_kanal_gilt_als_getrennt() {
        let pings = std::sync::Arc::default();
        let kanal = Box::new(Stumm {
            start: tokio::time::Instant::now(),
            pings: std::sync::Arc::clone(&pings),
        });
        let (_tx, rx) = mpsc::unbounded_channel();
        let (ereignisse, mut empfang) = broadcast::channel(4);
        let start = tokio::time::Instant::now();
        schleife(kanal, rx, ereignisse).await;
        assert_eq!(empfang.recv().await.unwrap()["typ"], "getrennt");
        // pinged at 30 s and 60 s, gave up at the first tick after TOT_NACH (90 s)
        assert_eq!(pings.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert_eq!(start.elapsed(), LEBENSZEICHEN * 3);
    }

    /// FE-15: the late failure of a request on a closed socket leaves the new socket open.
    #[tokio::test]
    async fn alte_anfrage_trennt_neue_verbindung_nicht() {
        async fn verbinden(r: &Relais) -> mpsc::UnboundedReceiver<Auftrag> {
            let (tx, rx) = mpsc::unbounded_channel();
            let aufgabe = tokio::spawn(std::future::pending());
            r.zustand.lock().await.verbindung = Some(Verbindung { tx, aufgabe });
            rx
        }
        let r = Relais::default();
        let alt = verbinden(&r).await;
        let a = r.abschicken_offen("abholen", Value::Null).await.unwrap();
        r.sperren().await;
        drop(alt);
        let neu = verbinden(&r).await;
        assert!(r.antwort(a).await.is_err());
        assert!(r.ist_verbunden().await);

        // A failure on the current socket still closes it.
        let b = r.abschicken_offen("abholen", Value::Null).await.unwrap();
        drop(neu);
        assert!(r.antwort(b).await.is_err());
        assert!(r.zustand.lock().await.verbindung.is_none());
    }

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
