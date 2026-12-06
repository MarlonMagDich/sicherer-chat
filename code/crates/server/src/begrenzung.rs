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
    /// Key-package lookups per session token.
    pub const SCHLUESSELPAKETE: (u32, u64) = (60, 3600);
    pub const KONTAKTCODE: (u32, u64) = (20, 3600);
    pub const EINWURF: (u32, u64) = (3000, 3600);
    pub const DATEI: (u32, u64) = (200, 3600);
    /// Linking: packages stored per session, channel polls per IP (every 2 s for 10 min).
    pub const KOPPLUNG_ABLEGEN: (u32, u64) = (30, 3600);
    pub const KOPPLUNG_ABHOLEN: (u32, u64) = (900, 3600);
    pub const GERAETETICKET: (u32, u64) = (20, 3600);
    /// Push subscription changes per session (BA-09).
    pub const PUSH_ABO: (u32, u64) = (30, 3600);
}

/// Fixed-window counters keyed by a string (e.g. `ip:…:anmeldung`, `sitzung:…:pakete`).
#[derive(Default)]
pub struct Begrenzer {
    fenster: Mutex<HashMap<String, (u64, u32)>>,
}

impl Begrenzer {
    /// Counts one request; `Err(ZuViele)` once `max` is exceeded within the window.
    pub fn zaehlen(
        &self,
        schluessel: String,
        (max, dauer): (u32, u64),
        jetzt: u64,
    ) -> Result<(), Fehler> {
        let mut f = self.fenster.lock().unwrap_or_else(|e| e.into_inner());
        let start = jetzt - jetzt % dauer;
        let eintrag = f.entry(schluessel).or_insert((start, 0));
        if eintrag.0 != start {
            *eintrag = (start, 0);
        }
        if eintrag.1 >= max {
            return Err(Fehler::ZuViele);
        }
        eintrag.1 += 1;
        Ok(())
    }

    /// Drops windows that ended (called by the hourly expiry task).
    pub fn aufraeumen(&self, jetzt: u64) {
        let mut f = self.fenster.lock().unwrap_or_else(|e| e.into_inner());
        // Longest window is one hour.
        f.retain(|_, (start, _)| *start + 3600 > jetzt);
    }
}

/// Client IP for rate limiting only (`None` if unknown, e.g. in-process tests).
pub struct ClientIp(pub Option<IpAddr>);

impl ClientIp {
    /// Rate-limit key for this client and purpose.
    pub fn schluessel(&self, zweck: &str) -> String {
        match self.0 {
            Some(ip) => format!("ip:{ip}:{zweck}"),
            None => format!("ip:-:{zweck}"),
        }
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
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip());
        let kopf = parts
            .headers
            .get("cf-connecting-ip")
            .and_then(|v| v.to_str().ok());
        Ok(Self(client_ip(peer, kopf, z.konfig.vertrauter_proxy)))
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
        assert!(b.fenster.lock().unwrap().is_empty());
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
