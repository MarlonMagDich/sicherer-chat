//! Push wake-ups without content (BA-09, R-12, D-22).
//!
//! A push only wakes a device so it fetches its mailboxes; it never carries content, sender,
//! chat or mailbox id. Web Push sends an empty body (no payload encryption needed), so the
//! service worker can only show the generic „Neue Nachricht“.
//!
//! VAPID (RFC 8292): the server's P-256 key comes from the access entry `vapid` via
//! `CHAT_VAPID_PRIVAT` (base64url, 32-byte scalar); the public key is derived and handed to
//! clients for `applicationServerKey`. Without the key, push is off.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};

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
    fn falsche_schluessel_abgelehnt() {
        assert!(Vapid::lesen("kein base64!", "https://x".into()).is_err());
        assert!(Vapid::lesen("AAAA", "https://x".into()).is_err());
        assert!(Vapid::lesen(PRIVAT, "http://x".into()).is_err());
    }
}
