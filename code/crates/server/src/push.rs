//! Push wake-ups without content (BA-09, R-12, D-22).
//!
//! A push only wakes a device so it fetches its mailboxes; it never carries content, sender,
//! chat or mailbox id. Web Push sends an empty body (no payload encryption needed), so the
//! service worker can only show the generic „Neue Nachricht“.
//!
//! VAPID (RFC 8292): the server's P-256 key comes from the access entry `vapid` via
//! `CHAT_VAPID_PRIVAT` (base64url, 32-byte scalar); the public key is derived and handed to
//! clients for `applicationServerKey`. Without the key, push is off.
//!
//! API (JSON):
//! - `GET /api/push` → `{vapid: <public key b64url> | null, arten: [...]}`
//! - `PUT /api/push {art, ziel}` (session): one subscription per device; `art` = `webpush`
//!   (`ziel` = endpoint URL of a known push service). `fcm` (BA-14) and `apns` (BA-15) are
//!   further [`Anbieter`] implementations.
//! - `DELETE /api/push` (session): push off for this device.
//!
//! Wake-ups: mailboxes are not linked to accounts, so a device with push on is remembered for
//! each mailbox it fetches (`push_wecker`, refreshed daily, dropped after 30 days unused or
//! with the subscription/device). A deposit wakes those devices except the depositing one and
//! devices online on a WebSocket (they get the `neu` hint), at most once per
//! [`MINDESTABSTAND`] seconds per device. Expired subscriptions (404/410) are deleted.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::begrenzung::grenze;
use crate::konto::Sitzung;
use crate::relais::Postfach;
use crate::{Fehler, Zustand};

/// Minimum seconds between two pushes to the same device.
pub const MINDESTABSTAND: u64 = 30;
/// Wake-up registrations not refreshed for this many days are dropped.
pub const WECKER_TAGE: i64 = 30;
/// Push TTL at the push service (D-06: nothing waits longer than 4 days).
const TTL_SEKUNDEN: u64 = 4 * 24 * 3600;
/// Maximum endpoint length.
const MAX_ZIEL: usize = 1024;
/// Web Push services of the supported browsers (host or parent domain).
const WEBPUSH_DIENSTE: &[&str] = &[
    "fcm.googleapis.com",
    "push.services.mozilla.com",
    "web.push.apple.com",
    "notify.windows.com",
];

/// True for hosts of the known Web Push services (Chrome also uses `jmt<n>.google.com`).
fn webpush_dienst(host: &str) -> bool {
    let google = host
        .strip_suffix(".google.com")
        .and_then(|h| h.strip_prefix("jmt"))
        .is_some_and(|n| !n.is_empty() && n.len() <= 3 && n.bytes().all(|b| b.is_ascii_digit()));
    google
        || WEBPUSH_DIENSTE
            .iter()
            .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// VAPID JWT lifetime (RFC 8292 allows at most 24 h).
const JWT_SEKUNDEN: u64 = 12 * 3600;

/// The server's VAPID identity.
pub struct Vapid {
    schluessel: SigningKey,
    oeffentlich: Vec<u8>,
    /// `sub` claim: contact URL or `mailto:` (`CHAT_VAPID_KONTAKT`).
    kontakt: String,
}

/// Never prints the private key.
impl std::fmt::Debug for Vapid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Vapid")
            .field("oeffentlich", &self.oeffentlich_b64())
            .finish_non_exhaustive()
    }
}

impl Vapid {
    /// Reads the base64url private scalar.
    pub fn lesen(privat: &str, kontakt: String) -> Result<Self, String> {
        let roh = URL_SAFE_NO_PAD
            .decode(privat.trim())
            .map_err(|_| "CHAT_VAPID_PRIVAT: not base64url")?;
        let schluessel =
            SigningKey::from_slice(&roh).map_err(|_| "CHAT_VAPID_PRIVAT: not a P-256 key")?;
        let oeffentlich = schluessel
            .verifying_key()
            .to_sec1_point(false)
            .as_bytes()
            .to_vec();
        if !(kontakt.starts_with("https://") || kontakt.starts_with("mailto:")) {
            return Err("CHAT_VAPID_KONTAKT must start with https:// or mailto:".into());
        }
        Ok(Self {
            schluessel,
            oeffentlich,
            kontakt,
        })
    }

    /// Uncompressed public key (65 bytes), base64url – the client's `applicationServerKey`.
    pub fn oeffentlich_b64(&self) -> String {
        URL_SAFE_NO_PAD.encode(&self.oeffentlich)
    }

    /// `Authorization` header value for a push service origin (`https://host[:port]`).
    pub fn kopfzeile(&self, aud: &str, jetzt: u64) -> String {
        let kopf = URL_SAFE_NO_PAD.encode(br#"{"typ":"JWT","alg":"ES256"}"#);
        let inhalt = URL_SAFE_NO_PAD.encode(
            serde_json::json!({ "aud": aud, "exp": jetzt + JWT_SEKUNDEN, "sub": self.kontakt })
                .to_string(),
        );
        let signiert = format!("{kopf}.{inhalt}");
        let sig: Signature = self.schluessel.sign(signiert.as_bytes());
        let sig = URL_SAFE_NO_PAD.encode(sig.to_bytes());
        format!("vapid t={signiert}.{sig}, k={}", self.oeffentlich_b64())
    }
}

/// Outcome of one push.
#[derive(Debug, PartialEq, Eq)]
pub enum Zustellung {
    Zugestellt,
    /// Subscription gone (404/410): delete it.
    Abgelaufen,
    Fehlgeschlagen,
}

type Zukunft<'a> = Pin<Box<dyn Future<Output = Zustellung> + Send + 'a>>;

/// A push provider. Web Push now; FCM (BA-14) and APNs (BA-15) plug in with their own `art`.
pub trait Anbieter: Send + Sync {
    /// Checks a subscription target before it is stored.
    fn ziel_pruefen(&self, ziel: &str) -> bool;
    /// Sends an empty wake-up to `ziel`.
    fn senden<'a>(&'a self, ziel: &'a str, jetzt: u64) -> Zukunft<'a>;
}

/// Web Push (RFC 8030) with VAPID, empty body.
pub struct WebPush {
    vapid: Arc<Vapid>,
    client: reqwest::Client,
    /// Tests only: also `http://127.0.0.1:<port>` endpoints.
    lokal: bool,
}

impl WebPush {
    pub fn neu(vapid: Arc<Vapid>, lokal: bool) -> Self {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default();
        Self {
            vapid,
            client,
            lokal,
        }
    }

    /// Origin (`aud`) of an allowed endpoint, else None.
    fn herkunft(&self, ziel: &str) -> Option<String> {
        if ziel.len() > MAX_ZIEL {
            return None;
        }
        let url = reqwest::Url::parse(ziel).ok()?;
        let host = url.host_str()?;
        let erlaubt = match url.scheme() {
            "https" => url.port().is_none() && webpush_dienst(host),
            "http" => self.lokal && host == "127.0.0.1",
            _ => false,
        };
        if !erlaubt || !url.username().is_empty() || url.password().is_some() {
            return None;
        }
        Some(url.origin().ascii_serialization())
    }
}

impl Anbieter for WebPush {
    fn ziel_pruefen(&self, ziel: &str) -> bool {
        self.herkunft(ziel).is_some()
    }

    fn senden<'a>(&'a self, ziel: &'a str, jetzt: u64) -> Zukunft<'a> {
        Box::pin(async move {
            let Some(aud) = self.herkunft(ziel) else {
                return Zustellung::Abgelaufen;
            };
            let antwort = self
                .client
                .post(ziel)
                .header("Authorization", self.vapid.kopfzeile(&aud, jetzt))
                .header("TTL", TTL_SEKUNDEN.to_string())
                .header("Urgency", "high")
                .header("Content-Length", "0")
                .body(Vec::new())
                .send()
                .await;
            match antwort.map(|a| a.status().as_u16()) {
                Ok(200..=299) => Zustellung::Zugestellt,
                Ok(404 | 410) => Zustellung::Abgelaufen,
                Ok(s) => {
                    tracing::warn!(status = s, "web push rejected");
                    Zustellung::Fehlgeschlagen
                }
                Err(_) => Zustellung::Fehlgeschlagen,
            }
        })
    }
}

/// Providers by `art`, plus who is online and when each device was last woken.
#[derive(Default)]
pub struct Verteiler {
    anbieter: HashMap<&'static str, Arc<dyn Anbieter>>,
    online: std::sync::Mutex<HashMap<i64, u32>>,
    zuletzt: std::sync::Mutex<HashMap<i64, u64>>,
}

impl Verteiler {
    pub fn neu(vapid: Option<Arc<Vapid>>, lokal: bool) -> Self {
        let mut anbieter: HashMap<&'static str, Arc<dyn Anbieter>> = HashMap::new();
        if let Some(v) = vapid {
            anbieter.insert("webpush", Arc::new(WebPush::neu(v, lokal)));
        }
        Self {
            anbieter,
            ..Self::default()
        }
    }

    /// Registers an open WebSocket of `geraet`; the guard deregisters it.
    pub fn anwesend(z: &Zustand, geraet: i64) -> Anwesenheit {
        *z.push
            .online
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(geraet)
            .or_default() += 1;
        Anwesenheit {
            z: z.clone(),
            geraet,
        }
    }

    fn ist_online(&self, geraet: i64) -> bool {
        self.online
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&geraet)
            .is_some_and(|n| *n > 0)
    }

    /// True if `geraet` may be woken now (and records it).
    fn faellig(&self, geraet: i64, jetzt: u64) -> bool {
        let mut z = self.zuletzt.lock().unwrap_or_else(|e| e.into_inner());
        if z.len() > 100_000 {
            z.retain(|_, t| *t + MINDESTABSTAND > jetzt);
        }
        match z.get(&geraet) {
            Some(t) if *t + MINDESTABSTAND > jetzt => false,
            _ => {
                z.insert(geraet, jetzt);
                true
            }
        }
    }
}

/// An open, logged-in WebSocket of a device.
pub struct Anwesenheit {
    z: Zustand,
    geraet: i64,
}

impl Drop for Anwesenheit {
    fn drop(&mut self) {
        let mut o = self.z.push.online.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = o.get_mut(&self.geraet) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                o.remove(&self.geraet);
            }
        }
    }
}

pub fn routen() -> Router<Zustand> {
    Router::new().route("/api/push", get(info).put(setzen).delete(loeschen))
}

async fn info(State(z): State<Zustand>) -> Json<Value> {
    let arten: Vec<&str> = z.push.anbieter.keys().copied().collect();
    Json(json!({
        "vapid": z.konfig.vapid.as_ref().map(|v| v.oeffentlich_b64()),
        "arten": arten,
    }))
}

#[derive(Deserialize)]
struct Abo {
    art: String,
    ziel: String,
}

async fn setzen(
    State(z): State<Zustand>,
    s: Sitzung,
    Json(a): Json<Abo>,
) -> Result<StatusCode, Fehler> {
    z.begrenzer
        .zaehlen(s.schluessel("push"), grenze::PUSH_ABO, z.jetzt())?;
    let anbieter = z
        .push
        .anbieter
        .get(a.art.as_str())
        .ok_or(Fehler::Ungueltig("art"))?;
    if !anbieter.ziel_pruefen(&a.ziel) {
        return Err(Fehler::Ungueltig("ziel"));
    }
    z.db().execute(
        "INSERT INTO push_abos (geraet, art, ziel, tag) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (geraet) DO UPDATE SET art = excluded.art, ziel = excluded.ziel, tag = excluded.tag",
        params![s.geraet, a.art, a.ziel, z.heute()],
    )?;
    Ok(StatusCode::NO_CONTENT)
}

async fn loeschen(State(z): State<Zustand>, s: Sitzung) -> Result<StatusCode, Fehler> {
    z.db()
        .execute("DELETE FROM push_abos WHERE geraet = ?1", [s.geraet])?;
    Ok(StatusCode::NO_CONTENT)
}

/// A device with push on fetched `p`: remember that `p` wakes it (refreshed once a day).
pub fn merken(z: &Zustand, geraet: i64, p: &Postfach) -> Result<(), Fehler> {
    z.db().execute(
        "INSERT INTO push_wecker (art, schluessel, geraet, tag)
         SELECT ?1, ?2, geraet, ?4 FROM push_abos WHERE geraet = ?3
         ON CONFLICT (art, schluessel, geraet) DO UPDATE SET tag = excluded.tag
         WHERE push_wecker.tag < excluded.tag",
        params![p.art, p.schluessel, geraet, z.heute()],
    )?;
    Ok(())
}

/// Something was deposited into `p` by `absender`: wake the other registered devices.
pub fn wecken(z: &Zustand, p: &Postfach, absender: i64) {
    if z.push.anbieter.is_empty() {
        return;
    }
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let ziele: Vec<(i64, String, String)> = {
        let conn = z.db();
        let Ok(mut q) = conn.prepare_cached(
            "SELECT a.geraet, a.art, a.ziel FROM push_wecker w JOIN push_abos a ON a.geraet = w.geraet
             WHERE w.art = ?1 AND w.schluessel = ?2 AND w.geraet != ?3",
        ) else {
            return;
        };
        q.query_map(params![p.art, p.schluessel, absender], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .and_then(|z| z.collect())
        .unwrap_or_default()
    };
    let jetzt = z.jetzt();
    for (geraet, art, ziel) in ziele {
        if z.push.ist_online(geraet) || !z.push.faellig(geraet, jetzt) {
            continue;
        }
        let Some(anbieter) = z.push.anbieter.get(art.as_str()).cloned() else {
            continue;
        };
        let z = z.clone();
        handle.spawn(async move {
            if anbieter.senden(&ziel, jetzt).await == Zustellung::Abgelaufen {
                let _ = z.db().execute(
                    "DELETE FROM push_abos WHERE geraet = ?1 AND ziel = ?2",
                    params![geraet, ziel],
                );
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::VerifyingKey;
    use p256::ecdsa::signature::Verifier;

    const PRIVAT: &str = "AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA";

    #[test]
    fn jwt_signiert_und_verifizierbar() {
        let v = Vapid::lesen(PRIVAT, "https://chat.example".into()).unwrap();
        let h = v.kopfzeile("https://push.example", 1000);
        let (t, k) = h
            .strip_prefix("vapid t=")
            .unwrap()
            .split_once(", k=")
            .unwrap();
        assert_eq!(k, v.oeffentlich_b64());
        let teile: Vec<&str> = t.split('.').collect();
        let inhalt: serde_json::Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(teile[1]).unwrap()).unwrap();
        assert_eq!(inhalt["aud"], "https://push.example");
        assert_eq!(inhalt["exp"], 1000 + JWT_SEKUNDEN);
        assert_eq!(inhalt["sub"], "https://chat.example");
        let vk = VerifyingKey::from_sec1_bytes(&URL_SAFE_NO_PAD.decode(k).unwrap()).unwrap();
        let sig = Signature::from_slice(&URL_SAFE_NO_PAD.decode(teile[2]).unwrap()).unwrap();
        vk.verify(format!("{}.{}", teile[0], teile[1]).as_bytes(), &sig)
            .unwrap();
    }

    #[test]
    fn nur_bekannte_push_dienste() {
        let w = WebPush::neu(
            Arc::new(Vapid::lesen(PRIVAT, "https://x".into()).unwrap()),
            false,
        );
        for gut in [
            "https://fcm.googleapis.com/fcm/send/abc",
            "https://jmt17.google.com/fcm/send/abc",
            "https://updates.push.services.mozilla.com/wpush/v2/abc",
            "https://web.push.apple.com/abc",
            "https://wns2-am3p.notify.windows.com/w/?token=abc",
        ] {
            assert!(w.ziel_pruefen(gut), "{gut}");
        }
        for schlecht in [
            "http://fcm.googleapis.com/x",
            "https://fcm.googleapis.com:8443/x",
            "https://docs.google.com/x",
            "https://jmt.google.com/x",
            "https://jmtx.google.com/x",
            "https://jmt17.google.com.evil.example/x",
            "https://user:pw@fcm.googleapis.com/x",
            "http://127.0.0.1:8080/x",
        ] {
            assert!(!w.ziel_pruefen(schlecht), "{schlecht}");
        }
    }

    #[test]
    fn falsche_schluessel_abgelehnt() {
        assert!(Vapid::lesen("kein base64!", "https://x".into()).is_err());
        assert!(Vapid::lesen("AAAA", "https://x".into()).is_err());
        assert!(Vapid::lesen(PRIVAT, "http://x".into()).is_err());
    }
}
