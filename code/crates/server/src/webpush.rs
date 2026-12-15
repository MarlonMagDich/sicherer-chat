//! Web Push provider (split from `push.rs`, BA-13 T08): VAPID (RFC 8292) identity and the
//! RFC 8030 sender with an empty body, restricted to the known push services.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};

use crate::push::{Anbieter, Ton, Zukunft, Zustellung};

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

    fn senden<'a>(&'a self, ziel: &'a str, _ton: Ton, jetzt: u64) -> Zukunft<'a> {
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
