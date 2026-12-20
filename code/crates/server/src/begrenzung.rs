//! Rate limits (memory only) and the client IP. The IP is never logged or stored; it is used
//! only as an in-memory rate-limit key. `CF-Connecting-IP` is trusted only when the TCP peer is
//! the configured `cloudflared` address (`CHAT_VERTRAUTER_PROXY`), otherwise the peer address
//! counts (header spoofing from elsewhere has no effect).

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;

use crate::{Fehler, Zustand};

/// Named limits: (max requests, window in seconds).
pub mod grenze {
    pub const HERAUSFORDERUNG: (u32, u64) = (120, 3600);
    pub const REGISTRIERUNG: (u32, u64) = (10, 3600);
    pub const ANMELDUNG: (u32, u64) = (60, 3600);
    /// Username availability checks (need a valid invite in invite mode).
    pub const NAMENSPRUEFUNG: (u32, u64) = (60, 3600);
    /// Key-package lookups per account (PB-02).
    pub const SCHLUESSELPAKETE: (u32, u64) = (60, 3600);
    /// Directory lookups (name → inbox certificates) per account (PA2-02).
    pub const VERZEICHNIS: (u32, u64) = (120, 3600);
    /// Key-package lookups of one name by one account (PB-02; per pair since PB2-02).
    pub const SCHLUESSELPAKETE_ZIEL: (u32, u64) = (30, 3600);
    /// Contact-request deposits per sending account (PB-02: name probing by deposit).
    pub const ANFRAGE: (u32, u64) = (100, 3600);
    /// Contact requests from one account into one account (PB-06; per pair since PB2-02).
    pub const ANFRAGE_ZIEL: (u32, u64) = (10, 3600);
    /// Deposits from one account into one device inbox (PB-06; per pair since PB2-02).
    pub const GERAET_ZIEL: (u32, u64) = (600, 3600);
    pub const KONTAKTCODE: (u32, u64) = (20, 3600);
    pub const EINWURF: (u32, u64) = (3000, 3600);
    /// New group mailboxes per account (PB-08).
    pub const GRUPPE_ANLEGEN: (u32, u64) = (100, 3600);
    pub const DATEI: (u32, u64) = (200, 3600);
    /// Linking: packages stored per session, channel polls per IP (every 2 s for 10 min).
    pub const KOPPLUNG_ABLEGEN: (u32, u64) = (30, 3600);
    pub const KOPPLUNG_ABHOLEN: (u32, u64) = (900, 3600);
    pub const GERAETETICKET: (u32, u64) = (20, 3600);
    /// Push subscription changes per session (BA-09).
    pub const PUSH_ABO: (u32, u64) = (30, 3600);
    /// Reports per account and day (BA-14).
    pub const MELDUNG: (u32, u64) = (10, 86_400);
    /// Typing signals per device and chat mailbox (AE-23, BA-33): ~1 per 3 s.
    pub const TIPPT: (u32, u64) = (1, 3);
}

/// Max counters in memory (PB-03). When full, ended windows are dropped first; if it is still
/// full, an arbitrary eighth of the counters is dropped (PB2-01: bounded memory without a
/// service-wide lockout; the cost is that some counters restart).
pub const MAX_SCHLUESSEL: usize = 100_000;

/// One fixed window: start, length, amount counted so far.
struct Fenster {
    start: u64,
    dauer: u64,
    menge: u64,
}

/// Fixed-window counters keyed by a string (e.g. `ip:…:anmeldung`, `geraet:…:einwurf`).
pub struct Begrenzer {
    fenster: Mutex<HashMap<String, Fenster>>,
    kapazitaet: usize,
}

impl Default for Begrenzer {
    fn default() -> Self {
        Self::mit_kapazitaet(MAX_SCHLUESSEL)
    }
}

impl Begrenzer {
    /// Limiter holding at most `kapazitaet` counters (tests use a small one).
    pub fn mit_kapazitaet(kapazitaet: usize) -> Self {
        Self {
            fenster: Mutex::default(),
            kapazitaet,
        }
    }

    /// Counts one request; `Err(ZuViele)` once `max` is exceeded within the window.
    pub fn zaehlen(
        &self,
        schluessel: String,
        (max, dauer): (u32, u64),
        jetzt: u64,
    ) -> Result<(), Fehler> {
        self.menge(schluessel, 1, (max as u64, dauer), jetzt)
    }

    /// Adds `menge` (e.g. bytes) to the window; `Err(ZuViele)` if that would exceed `max`.
    pub fn menge(
        &self,
        schluessel: String,
        menge: u64,
        (max, dauer): (u64, u64),
        jetzt: u64,
    ) -> Result<(), Fehler> {
        let mut f = self.fenster.lock().unwrap_or_else(|e| e.into_inner());
        if !f.contains_key(&schluessel) && f.len() >= self.kapazitaet {
            f.retain(|_, w| w.start + w.dauer > jetzt);
            if f.len() >= self.kapazitaet {
                // PB2-01: never refuse everyone. Drop an arbitrary eighth (HashMap order is
                // randomly seeded per process); a flooder resets mostly its own fresh keys and
                // needs ~kapazitaet new keys to reset one given counter.
                let weg: Vec<String> = f.keys().take(self.kapazitaet / 8 + 1).cloned().collect();
                for k in weg {
                    f.remove(&k);
                }
            }
        }
        let start = jetzt - jetzt % dauer;
        let w = f.entry(schluessel).or_insert(Fenster {
            start,
            dauer,
            menge: 0,
        });
        if w.start != start {
            *w = Fenster {
                start,
                dauer,
                menge: 0,
            };
        }
        if w.menge.saturating_add(menge) > max {
            return Err(Fehler::ZuViele);
        }
        w.menge += menge;
        Ok(())
    }

    /// Drops windows that ended (called by the hourly expiry task).
    pub fn aufraeumen(&self, jetzt: u64) {
        let mut f = self.fenster.lock().unwrap_or_else(|e| e.into_inner());
        f.retain(|_, w| w.start + w.dauer > jetzt);
    }

    /// Counter keys (tests: which kind of key a path produced; values stay hashed).
    #[doc(hidden)]
    pub fn schluessel_fuer_tests(&self) -> Vec<String> {
        let f = self.fenster.lock().unwrap_or_else(|e| e.into_inner());
        f.keys().cloned().collect()
    }

    /// Number of counters in memory.
    pub fn anzahl(&self) -> usize {
        self.fenster.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

/// Request extension of the onion listener (`CHAT_ONION_ADRESSE`, BA-20): the request came
/// through the Tor onion service, so there is no client IP.
#[derive(Clone, Copy, Debug)]
pub struct Onion;

/// All Tor users share one onion bucket per purpose; it allows this many times the per-IP
/// limit (BA-20). The per-identity limit below keeps one device/invite/ticket at the IP limit.
pub const ONION_FAKTOR: u32 = 50;

/// Where a request came from, for rate limiting only.
pub enum ClientIp {
    /// Clearnet: client IP (`None` if unknown, e.g. in-process tests).
    Ip(Option<IpAddr>),
    /// Onion listener: no client IP exists; limits key on what the request names.
    Onion,
}

impl ClientIp {
    /// The address block one client controls (PB-03): IPv4 address, IPv6 /64 (an end user
    /// usually gets at least a /64, so single IPv6 addresses are free to rotate). All onion
    /// clients form one block `onion`.
    pub fn praefix(&self) -> String {
        match self {
            Self::Onion => "onion".into(),
            Self::Ip(ip) => match ip.map(|ip| ip.to_canonical()) {
                Some(IpAddr::V4(v4)) => v4.to_string(),
                Some(IpAddr::V6(v6)) => {
                    let s = v6.segments();
                    format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
                }
                None => "-".into(),
            },
        }
    }

    pub fn ist_onion(&self) -> bool {
        matches!(self, Self::Onion)
    }

    /// Rate-limit key for this client and purpose (clearnet).
    pub fn schluessel(&self, zweck: &str) -> String {
        format!("ip:{}:{zweck}", self.praefix())
    }

    /// Counts one request of `zweck`. Clearnet: per IP block, as before. Onion (BA-20): one
    /// shared bucket with `ONION_FAKTOR` × `grenze`, plus `grenze` per `kennung` (device key,
    /// invite, ticket, pairing channel – hashed, never kept in clear) when the request names one.
    pub fn zaehlen(
        &self,
        b: &Begrenzer,
        zweck: &str,
        kennung: Option<&[u8]>,
        grenze: (u32, u64),
        jetzt: u64,
    ) -> Result<(), Fehler> {
        if !self.ist_onion() {
            return b.zaehlen(self.schluessel(zweck), grenze, jetzt);
        }
        if let Some(k) = kennung {
            use sha2::Digest;
            let h = sha2::Sha256::digest(k);
            let kurz: String = h[..12].iter().map(|x| format!("{x:02x}")).collect();
            b.zaehlen(format!("onion:{zweck}:{kurz}"), grenze, jetzt)?;
        }
        let (max, dauer) = grenze;
        b.zaehlen(
            format!("onion:{zweck}"),
            (max.saturating_mul(ONION_FAKTOR), dauer),
            jetzt,
        )
    }
}

/// Resolves the client IP from the socket peer and, only behind the trusted proxy, from
/// `CF-Connecting-IP`.
pub fn client_ip(
    peer: Option<IpAddr>,
    kopf: Option<&str>,
    proxy: Option<IpAddr>,
) -> Option<IpAddr> {
    match (peer, proxy) {
        (Some(p), Some(v)) if p == v => kopf.and_then(|k| k.trim().parse().ok()).or(Some(p)),
        _ => peer,
    }
}

impl FromRequestParts<Zustand> for ClientIp {
    type Rejection = Fehler;

    async fn from_request_parts(parts: &mut Parts, z: &Zustand) -> Result<Self, Fehler> {
        // Onion listener: ignore any CF-Connecting-IP header (tor never sets one).
        if parts.extensions.get::<Onion>().is_some() {
            return Ok(Self::Onion);
        }
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip());
        let kopf = parts
            .headers
            .get("cf-connecting-ip")
            .and_then(|v| v.to_str().ok());
        Ok(Self::Ip(client_ip(peer, kopf, z.konfig.vertrauter_proxy)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fenster_zaehlt_und_setzt_zurueck() {
        let b = Begrenzer::default();
        for _ in 0..3 {
            b.zaehlen("k".into(), (3, 60), 120).unwrap();
        }
        assert_eq!(b.zaehlen("k".into(), (3, 60), 150), Err(Fehler::ZuViele));
        b.zaehlen("k".into(), (3, 60), 180).unwrap();
        b.aufraeumen(180 + 3600);
        assert_eq!(b.anzahl(), 0);
    }

    #[test]
    fn onion_schluessel_gehasht_und_getrennt() {
        let b = Begrenzer::default();
        ClientIp::Onion
            .zaehlen(&b, "anmeldung", Some(b"GERAETESCHLUESSEL"), (1, 60), 0)
            .unwrap();
        assert_eq!(
            ClientIp::Onion.zaehlen(&b, "anmeldung", Some(b"GERAETESCHLUESSEL"), (1, 60), 1),
            Err(Fehler::ZuViele)
        );
        ClientIp::Onion
            .zaehlen(&b, "anmeldung", Some(b"anderes"), (1, 60), 1)
            .unwrap();
        ClientIp::Ip(None)
            .zaehlen(&b, "anmeldung", Some(b"GERAETESCHLUESSEL"), (1, 60), 1)
            .unwrap();
        let f = b.fenster.lock().unwrap();
        assert!(f.keys().all(|k| !k.contains("GERAETESCHLUESSEL")));
        assert!(f.contains_key("onion:anmeldung"));
        assert_eq!(ClientIp::Onion.praefix(), "onion");
    }

    #[test]
    fn cf_kopf_nur_vom_proxy() {
        let proxy: IpAddr = "172.20.0.5".parse().unwrap();
        let echt: IpAddr = "203.0.113.9".parse().unwrap();
        let fremd: IpAddr = "198.51.100.1".parse().unwrap();
        assert_eq!(
            client_ip(Some(proxy), Some("203.0.113.9"), Some(proxy)),
            Some(echt)
        );
        assert_eq!(
            client_ip(Some(fremd), Some("203.0.113.9"), Some(proxy)),
            Some(fremd)
        );
        assert_eq!(
            client_ip(Some(fremd), Some("203.0.113.9"), None),
            Some(fremd)
        );
        assert_eq!(
            client_ip(Some(proxy), Some("kaputt"), Some(proxy)),
            Some(proxy)
        );
    }
}
