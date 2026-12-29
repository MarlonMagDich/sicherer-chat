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
//!   (`ziel` = endpoint URL of a known push service) or `fcm` (`ziel` = FCM registration token,
//!   [`crate::fcm`], BA-14) or `apns` (`ziel` = APNs device token, hex; [`crate::apns`],
//!   BA-21: alert „Neue Nachricht“, the only push with visible text, still without content).
//!   Optional `ton` (BA-30, R-33): `standard` (default), `eigen` (the app's own sound) or `aus`
//!   (silent); only APNs uses it (the alert's sound), Android picks the sound locally.
//! - `DELETE /api/push` (session): push off for this device.
//!
//! Wake-ups: mailboxes are not linked to accounts, so a device with push on is remembered for
//! each mailbox it fetches (`push_wecker`, refreshed daily, dropped after 30 days unused or
//! with the subscription/device). A deposit wakes those devices except the depositing one (group
//! mailboxes: the depositing account), commits and deposits marked `still` (FE-09), and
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
use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::begrenzung::grenze;
use crate::konto::Sitzung;
use crate::relais::Postfach;
pub use crate::webpush::{Vapid, WebPush};
use crate::{Eingabe, Fehler, Zustand};

/// Minimum seconds between two pushes to the same device.
pub const MINDESTABSTAND: u64 = 30;
/// Wake-up registrations not refreshed for this many days are dropped.
pub const WECKER_TAGE: i64 = 30;

/// Outcome of one push.
#[derive(Debug, PartialEq, Eq)]
pub enum Zustellung {
    Zugestellt,
    /// Subscription gone (404/410): delete it.
    Abgelaufen,
    Fehlgeschlagen,
}

pub(crate) type Zukunft<'a> = Pin<Box<dyn Future<Output = Zustellung> + Send + 'a>>;

/// A push provider (`art`): Web Push, FCM (BA-14), APNs (BA-21).
pub trait Anbieter: Send + Sync {
    /// Checks a subscription target before it is stored.
    fn ziel_pruefen(&self, ziel: &str) -> bool;
    /// Sends an empty wake-up to `ziel` (`ton`: the device's sound choice, see [`Ton`]).
    fn senden<'a>(&'a self, ziel: &'a str, ton: Ton, jetzt: u64) -> Zukunft<'a>;
}

/// Notification sound a device chose (BA-30); never anything about the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ton {
    #[default]
    Standard,
    Eigen,
    Aus,
}

impl Ton {
    pub fn lesen(t: &str) -> Option<Self> {
        match t {
            "standard" => Some(Self::Standard),
            "eigen" => Some(Self::Eigen),
            "aus" => Some(Self::Aus),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Eigen => "eigen",
            Self::Aus => "aus",
        }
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
    pub fn neu(k: &crate::Konfig) -> Self {
        let mut anbieter: HashMap<&'static str, Arc<dyn Anbieter>> = HashMap::new();
        if let Some(v) = k.vapid.clone() {
            anbieter.insert("webpush", Arc::new(WebPush::neu(v, k.push_lokal)));
        }
        if let Some(f) = k.fcm.clone() {
            anbieter.insert(
                "fcm",
                Arc::new(crate::fcm::Fcm::neu(f, k.fcm_basis.clone())),
            );
        }
        if let Some(a) = k.apns.clone() {
            anbieter.insert(
                "apns",
                Arc::new(crate::apns::Apns::neu(a, k.apns_basis.clone())),
            );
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
        self.online_anzahl(geraet) > 0
    }

    /// Logged-in WebSockets of `geraet`.
    pub fn online_anzahl(&self, geraet: i64) -> u32 {
        self.online
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&geraet)
            .copied()
            .unwrap_or(0)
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
    #[serde(default)]
    ton: Option<String>,
}

async fn setzen(
    State(z): State<Zustand>,
    s: Sitzung,
    Eingabe(a): Eingabe<Abo>,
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
    let ton = match a.ton.as_deref() {
        None => Ton::Standard,
        Some(t) => Ton::lesen(t).ok_or(Fehler::Ungueltig("ton"))?,
    };
    z.db().execute(
        "INSERT INTO push_abos (geraet, art, ziel, tag, ton) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (geraet) DO UPDATE SET art = excluded.art, ziel = excluded.ziel,
           tag = excluded.tag, ton = excluded.ton",
        params![s.geraet, a.art, a.ziel, z.heute(), ton.name()],
    )?;
    Ok(StatusCode::NO_CONTENT)
}

async fn loeschen(State(z): State<Zustand>, s: Sitzung) -> Result<StatusCode, Fehler> {
    z.db()
        .execute("DELETE FROM push_abos WHERE geraet = ?1", [s.geraet])?;
    Ok(StatusCode::NO_CONTENT)
}

/// A device with push on fetched `p`: remember that `p` wakes it (refreshed once a day), unless
/// the device muted that chat (`stumm`, sent with every fetch; BA-30, AU-30: the server learns
/// only this flag, the push stays content-free).
pub fn merken(z: &Zustand, geraet: i64, p: &Postfach, stumm: bool) -> Result<(), Fehler> {
    z.db().execute(
        "INSERT INTO push_wecker (art, schluessel, geraet, tag, stumm)
         SELECT ?1, ?2, geraet, ?4, ?5 FROM push_abos WHERE geraet = ?3
         ON CONFLICT (art, schluessel, geraet) DO UPDATE SET tag = excluded.tag, stumm = excluded.stumm
         WHERE push_wecker.tag < excluded.tag OR push_wecker.stumm != excluded.stumm",
        params![p.art, p.schluessel, geraet, z.heute(), stumm],
    )?;
    Ok(())
}

/// Something was deposited into `p` by `absender`: wake the other registered devices. In group
/// mailboxes the sender's own account is left out (FE-09): its other devices get only the own
/// message or sync items, never something new. Device inboxes are not filtered (remote wipe).
pub fn wecken(z: &Zustand, p: &Postfach, absender: &Sitzung) {
    if z.push.anbieter.is_empty() {
        return;
    }
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let ziele: Vec<(i64, String, String, String)> = {
        let conn = z.db();
        let Ok(mut q) = conn.prepare_cached(
            "SELECT a.geraet, a.art, a.ziel, a.ton FROM push_wecker w JOIN push_abos a ON a.geraet = w.geraet
             WHERE w.art = ?1 AND w.schluessel = ?2 AND w.geraet != ?3 AND w.stumm = 0
             AND (w.art != ?4 OR w.geraet NOT IN (SELECT id FROM geraete WHERE konto = ?5))",
        ) else {
            return;
        };
        q.query_map(
            params![
                p.art,
                p.schluessel,
                absender.geraet,
                crate::db::art::GRUPPE,
                absender.konto
            ],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .and_then(|z| z.collect())
        .unwrap_or_default()
    };
    let jetzt = z.jetzt();
    for (geraet, art, ziel, ton) in ziele {
        let ton = Ton::lesen(&ton).unwrap_or_default();
        if z.push.ist_online(geraet) || !z.push.faellig(geraet, jetzt) {
            continue;
        }
        let Some(anbieter) = z.push.anbieter.get(art.as_str()).cloned() else {
            continue;
        };
        let z = z.clone();
        handle.spawn(async move {
            if anbieter.senden(&ziel, ton, jetzt).await == Zustellung::Abgelaufen {
                // FE-05: a dropped subscription was invisible in the logs.
                tracing::info!(geraet, art = %art, "push subscription expired, removed");
                let _ = z.db().execute(
                    "DELETE FROM push_abos WHERE geraet = ?1 AND ziel = ?2",
                    params![geraet, ziel],
                );
            }
        });
    }
}
