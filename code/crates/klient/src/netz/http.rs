//! Direct transport: HTTPS via reqwest, WSS via tokio-tungstenite; both rustls with the
//! platform verifier (OS trust store), 30 s timeouts.

use std::sync::Arc;
use std::time::Duration;

use super::{Anfrage, Antwort, Kanal, Methode, Transport, Zukunft};
use crate::fehler::{Ergebnis, KlientFehler};

/// Timeout of one HTTP request.
pub const ZEITLIMIT: Duration = Duration::from_secs(30);

/// Direct connection to `basis` (e.g. `https://chat.marlonmagdich.de`).
pub struct Direkt {
    basis: String,
    http: reqwest::Client,
    tls: Option<Arc<rustls::ClientConfig>>,
}

impl Direkt {
    /// Direct connection for a local test server only (`localhost`, loopback address): devices
    /// always reach the real server through Tor (D-34), so the core refuses anything else.
    pub fn lokal(basis: &str) -> Ergebnis<Self> {
        if !ist_lokal(basis) {
            return Err(KlientFehler::intern("ohne tor nur lokal"));
        }
        Self::neu(basis)
    }

    pub fn neu(basis: &str) -> Ergebnis<Self> {
        let basis = basis.trim_end_matches('/').to_owned();
        let https = basis.starts_with("https://");
        if !https && !basis.starts_with("http://") {
            return Err(KlientFehler::intern("basis"));
        }
        let http = reqwest::Client::builder()
            .timeout(ZEITLIMIT)
            .connect_timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("SichererChat")
            .build()
            .map_err(|_| KlientFehler::intern("http client"))?;
        let tls = if https {
            use rustls_platform_verifier::ConfigVerifierExt;
            let c = rustls::ClientConfig::with_platform_verifier()
                .map_err(|_| KlientFehler::intern("tls"))?;
            Some(Arc::new(c))
        } else {
            None
        };
        Ok(Self { basis, http, tls })
    }
}

/// `http(s)://localhost…`, `http(s)://127.x.x.x…` or `http(s)://[::1]…`.
pub fn ist_lokal(basis: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(basis) else {
        return false;
    };
    match url.host_str() {
        Some("localhost") => true,
        Some(h) => h
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<std::net::IpAddr>()
            .is_ok_and(|a| a.is_loopback()),
        None => false,
    }
}

impl Transport for Direkt {
    fn senden(&self, a: Anfrage) -> Zukunft<'_, Ergebnis<Antwort>> {
        Box::pin(async move {
            let methode = match a.methode {
                Methode::Get => reqwest::Method::GET,
                Methode::Post => reqwest::Method::POST,
                Methode::Put => reqwest::Method::PUT,
                Methode::Delete => reqwest::Method::DELETE,
            };
            let mut r = self
                .http
                .request(methode, format!("{}{}", self.basis, a.pfad));
            if let Some(s) = &a.sitzung {
                r = r.bearer_auth(s);
            }
            if let Some((k, typ)) = a.koerper {
                r = r.header(reqwest::header::CONTENT_TYPE, typ).body(k);
            }
            let antwort = r.send().await.map_err(|_| KlientFehler::netzwerk())?;
            let status = antwort.status().as_u16();
            let koerper = antwort
                .bytes()
                .await
                .map_err(|_| KlientFehler::netzwerk())?
                .to_vec();
            Ok(Antwort { status, koerper })
        })
    }

    fn kanal(&self, pfad: &str) -> Zukunft<'_, Ergebnis<Box<dyn Kanal>>> {
        let url = format!("{}{}", self.basis.replacen("http", "ws", 1), pfad);
        Box::pin(async move { super::ws::verbinden(&url, self.tls.clone()).await })
    }
}
