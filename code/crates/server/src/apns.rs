//! Apple Push Notification service for the iOS app (BA-21 T07, D-22).
//!
//! The push is an alert with the fixed text „Neue Nachricht“: no content, sender, chat or
//! mailbox id (`{"aps":{"alert":"Neue Nachricht","sound":"default"}}`, [`Apns::nachricht`]).
//! Token-based auth: the `.p8` key (access entry `apns-schluessel` via `CHAT_APNS_SCHLUESSEL`,
//! PEM or base64 of it) signs an ES256 provider JWT (`kid` = `CHAT_APNS_SCHLUESSEL_ID`, `iss` =
//! `CHAT_APNS_TEAM`), reused for 40 minutes (Apple: refresh no more often than every 20 and at
//! least every 60 minutes). `CHAT_APNS_THEMA` is the app's bundle id, `CHAT_APNS_UMGEBUNG`
//! `produktion` (default) or `entwicklung` (sandbox for Xcode builds). HTTP/2 to Apple.

use std::sync::{Arc, Mutex};

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde_json::{Value, json};

use crate::push::{Anbieter, Ton, Zukunft, Zustellung};

const PRODUKTION: &str = "https://api.push.apple.com";
const ENTWICKLUNG: &str = "https://api.sandbox.push.apple.com";
/// Provider token lifetime used here.
const TOKEN_SEKUNDEN: u64 = 40 * 60;
/// Undelivered wake-ups expire with the server's mailboxes (4 days).
const TTL_SEKUNDEN: u64 = 4 * 24 * 3600;
/// The only text a push carries (D-22).
pub const TEXT: &str = "Neue Nachricht";
/// The app's own notification sound in the iOS bundle (BA-30 T08).
pub const EIGENER_TON: &str = "benachrichtigung.caf";

/// APNs credentials and target.
pub struct Zugang {
    schluessel: EcdsaKeyPair,
    schluessel_id: String,
    team: String,
    thema: String,
    entwicklung: bool,
}

impl std::fmt::Debug for Zugang {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Zugang")
            .field("schluessel_id", &self.schluessel_id)
            .field("team", &self.team)
            .field("thema", &self.thema)
            .field("entwicklung", &self.entwicklung)
            .finish_non_exhaustive()
    }
}

impl Zugang {
    /// `p8`: the `.p8` file (PEM) or its base64 form (single-line `.env`).
    pub fn lesen(
        p8: &str,
        schluessel_id: &str,
        team: &str,
        thema: &str,
        entwicklung: bool,
    ) -> Result<Self, String> {
        let pem = if p8.contains("-----BEGIN") {
            p8.to_owned()
        } else {
            String::from_utf8(
                STANDARD
                    .decode(p8.trim())
                    .map_err(|_| "CHAT_APNS_SCHLUESSEL: neither PEM nor base64")?,
            )
            .map_err(|_| "CHAT_APNS_SCHLUESSEL: not UTF-8")?
        };
        // Strip the BEGIN/END markers wherever they are: the vault stores the key on one line
        // (`-----BEGIN PRIVATE KEY-----<base64>-----END PRIVATE KEY-----`), files have line breaks.
        let b64: String = pem
            .split("-----")
            .filter(|t| !t.starts_with("BEGIN ") && !t.starts_with("END "))
            .flat_map(|t| t.chars().filter(|c| !c.is_whitespace()))
            .collect();
        let der = STANDARD
            .decode(b64)
            .map_err(|_| "CHAT_APNS_SCHLUESSEL: not PEM")?;
        let schluessel = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &der)
            .map_err(|_| "CHAT_APNS_SCHLUESSEL: not a P-256 PKCS#8 key")?;
        let kennung = |s: &str, n: &str| {
            if s.len() == 10 && s.bytes().all(|b| b.is_ascii_alphanumeric()) {
                Ok(s.to_owned())
            } else {
                Err(format!("{n}: 10 letters/digits expected"))
            }
        };
        if thema.is_empty()
            || !thema
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b))
        {
            return Err("CHAT_APNS_THEMA: bundle id expected".into());
        }
        Ok(Self {
            schluessel,
            schluessel_id: kennung(schluessel_id, "CHAT_APNS_SCHLUESSEL_ID")?,
            team: kennung(team, "CHAT_APNS_TEAM")?,
            thema: thema.to_owned(),
            entwicklung,
        })
    }

    /// ES256 provider token.
    fn token(&self, jetzt: u64) -> Option<String> {
        let kopf = URL_SAFE_NO_PAD
            .encode(json!({ "alg": "ES256", "kid": self.schluessel_id }).to_string());
        let inhalt = URL_SAFE_NO_PAD.encode(json!({ "iss": self.team, "iat": jetzt }).to_string());
        let text = format!("{kopf}.{inhalt}");
        let sig = self
            .schluessel
            .sign(&SystemRandom::new(), text.as_bytes())
            .ok()?;
        Some(format!("{text}.{}", URL_SAFE_NO_PAD.encode(sig.as_ref())))
    }
}

pub struct Apns {
    zugang: Arc<Zugang>,
    client: reqwest::Client,
    basis: String,
    /// Provider token and its issue time.
    token: Mutex<Option<(String, u64)>>,
}

impl Apns {
    /// `basis`: endpoint, `None` = Apple (tests pass a local h2c fake).
    pub fn neu(zugang: Arc<Zugang>, basis: Option<String>) -> Self {
        let mut b = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none());
        if basis.as_deref().is_some_and(|b| b.starts_with("http://")) {
            b = b.http2_prior_knowledge();
        }
        let basis = basis.unwrap_or_else(|| {
            if zugang.entwicklung {
                ENTWICKLUNG.into()
            } else {
                PRODUKTION.into()
            }
        });
        Self {
            zugang,
            client: b.build().unwrap_or_default(),
            basis,
            token: Mutex::new(None),
        }
    }

    fn provider_token(&self, jetzt: u64) -> Option<String> {
        let mut t = self.token.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((tok, seit)) = t.as_ref()
            && jetzt < seit + TOKEN_SEKUNDEN
            && jetzt >= *seit
        {
            return Some(tok.clone());
        }
        let neu = self.zugang.token(jetzt)?;
        *t = Some((neu.clone(), jetzt));
        Some(neu)
    }

    /// The request body: the fixed alert, nothing about the message. The sound follows the
    /// device's choice (BA-30): system default, the app's own [`EIGENER_TON`] or none.
    pub fn nachricht(ton: Ton) -> Value {
        match ton {
            Ton::Standard => json!({ "aps": { "alert": TEXT, "sound": "default" } }),
            Ton::Eigen => json!({ "aps": { "alert": TEXT, "sound": EIGENER_TON } }),
            Ton::Aus => json!({ "aps": { "alert": TEXT } }),
        }
    }
}

/// APNs device tokens: hex, 32 bytes today, Apple allows them to grow.
fn token_gueltig(ziel: &str) -> bool {
    (64..=200).contains(&ziel.len())
        && ziel.len().is_multiple_of(2)
        && ziel.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Anbieter for Apns {
    fn ziel_pruefen(&self, ziel: &str) -> bool {
        token_gueltig(ziel)
    }

    fn senden<'a>(&'a self, ziel: &'a str, ton: Ton, jetzt: u64) -> Zukunft<'a> {
        Box::pin(async move {
            if !token_gueltig(ziel) {
                return Zustellung::Abgelaufen;
            }
            let Some(token) = self.provider_token(jetzt) else {
                return Zustellung::Fehlgeschlagen;
            };
            let antwort = self
                .client
                .post(format!("{}/3/device/{ziel}", self.basis))
                .header("authorization", format!("bearer {token}"))
                .header("apns-push-type", "alert")
                .header("apns-topic", &self.zugang.thema)
                .header("apns-priority", "10")
                .header("apns-expiration", (jetzt + TTL_SEKUNDEN).to_string())
                .header("apns-collapse-id", "neu")
                .header("content-type", "application/json")
                .body(Self::nachricht(ton).to_string())
                .send()
                .await;
            let Ok(a) = antwort else {
                return Zustellung::Fehlgeschlagen;
            };
            let status = a.status().as_u16();
            match status {
                200..=299 => Zustellung::Zugestellt,
                410 => Zustellung::Abgelaufen,
                400 | 403 => {
                    let text = a.text().await.unwrap_or_default();
                    if text.contains("BadDeviceToken") || text.contains("DeviceTokenNotForTopic") {
                        Zustellung::Abgelaufen
                    } else {
                        if text.contains("ProviderToken") {
                            *self.token.lock().unwrap_or_else(|e| e.into_inner()) = None;
                        }
                        tracing::warn!(status, "apns push rejected");
                        Zustellung::Fehlgeschlagen
                    }
                }
                s => {
                    tracing::warn!(status = s, "apns push rejected");
                    Zustellung::Fehlgeschlagen
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ton_nach_wahl() {
        use super::{Apns, Ton};
        assert_eq!(
            Apns::nachricht(Ton::Eigen).to_string(),
            r#"{"aps":{"alert":"Neue Nachricht","sound":"benachrichtigung.caf"}}"#
        );
        assert_eq!(
            Apns::nachricht(Ton::Aus).to_string(),
            r#"{"aps":{"alert":"Neue Nachricht"}}"#
        );
        assert_eq!(Apns::nachricht(Ton::Standard)["aps"]["sound"], "default");
        for t in [Ton::Standard, Ton::Eigen, Ton::Aus] {
            assert_eq!(Ton::lesen(t.name()), Some(t));
        }
        assert_eq!(Ton::lesen("laut"), None);
    }

    use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED, KeyPair, UnparsedPublicKey};
    use axum::Router;
    use axum::http::{HeaderMap, StatusCode, Uri};

    use super::*;

    type Log = Arc<Mutex<Vec<(String, HeaderMap, String)>>>;

    fn p8() -> (String, Vec<u8>) {
        let rng = SystemRandom::new();
        let doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let k = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, doc.as_ref()).unwrap();
        let pem = format!(
            "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
            STANDARD.encode(doc.as_ref())
        );
        (pem, k.public_key().as_ref().to_vec())
    }

    async fn fake() -> (String, Log) {
        let log: Log = Arc::default();
        let app = Router::new().fallback({
            let log = log.clone();
            move |uri: Uri, kopf: HeaderMap, body: String| async move {
                let weg = uri.path().ends_with("00");
                log.lock()
                    .unwrap()
                    .push((uri.path().to_owned(), kopf, body));
                if weg {
                    (StatusCode::GONE, r#"{"reason":"Unregistered"}"#)
                } else {
                    (StatusCode::OK, "")
                }
            }
        });
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        (format!("http://127.0.0.1:{port}"), log)
    }

    #[test]
    fn zugang_pruefen() {
        let (pem, _) = p8();
        assert!(Zugang::lesen(&pem, "ABC123DEFG", "TEAM123456", "de.x.chat", false).is_ok());
        let eine_zeile: String = pem.lines().collect();
        assert!(Zugang::lesen(&eine_zeile, "ABC123DEFG", "TEAM123456", "de.x.chat", false).is_ok());
        let b64 = STANDARD.encode(&eine_zeile);
        assert!(Zugang::lesen(&b64, "ABC123DEFG", "TEAM123456", "de.x.chat", false).is_ok());
        let b64 = STANDARD.encode(&pem);
        assert!(Zugang::lesen(&b64, "ABC123DEFG", "TEAM123456", "de.x.chat", false).is_ok());
        assert!(Zugang::lesen(&pem, "kurz", "TEAM123456", "de.x.chat", false).is_err());
        assert!(Zugang::lesen(&pem, "ABC123DEFG", "TEAM123456", "", false).is_err());
        assert!(Zugang::lesen("kein schluessel", "ABC123DEFG", "TEAM123456", "a", false).is_err());
        assert!(token_gueltig(&"ab".repeat(32)));
        assert!(!token_gueltig("abc"));
        assert!(!token_gueltig(&"zz".repeat(32)));
    }

    #[tokio::test]
    async fn push_ohne_inhalt() {
        let (pem, oeffentlich) = p8();
        let (basis, log) = fake().await;
        let z =
            Arc::new(Zugang::lesen(&pem, "ABC123DEFG", "TEAM123456", "de.x.chat", false).unwrap());
        let apns = Apns::neu(z, Some(basis));
        let ziel = "a1".repeat(32);
        let jetzt = 1_796_000_000;
        let t = Ton::Standard;
        assert_eq!(apns.senden(&ziel, t, jetzt).await, Zustellung::Zugestellt);
        assert_eq!(
            apns.senden(&ziel, t, jetzt + 60).await,
            Zustellung::Zugestellt
        );
        assert_eq!(
            apns.senden(&"00".repeat(32), t, jetzt).await,
            Zustellung::Abgelaufen
        );
        assert_eq!(
            apns.senden("kaputt", t, jetzt).await,
            Zustellung::Abgelaufen
        );
        let erste_auth = {
            let l = log.lock().unwrap();
            assert_eq!(l.len(), 3);
            let (pfad, kopf, body) = &l[0];
            // The logged payload: the fixed alert only.
            eprintln!("APNs payload: {body}");
            assert_eq!(pfad, &format!("/3/device/{ziel}"));
            assert_eq!(
                body,
                r#"{"aps":{"alert":"Neue Nachricht","sound":"default"}}"#
            );
            let v: Value = serde_json::from_str(body).unwrap();
            assert_eq!(v.as_object().unwrap().len(), 1);
            assert_eq!(v["aps"].as_object().unwrap().len(), 2);
            assert_eq!(kopf["apns-push-type"], "alert");
            assert_eq!(kopf["apns-topic"], "de.x.chat");
            assert_eq!(kopf["apns-collapse-id"], "neu");
            // Provider token reused, ES256 over header.claims with the .p8 key.
            let auth = kopf["authorization"].to_str().unwrap().to_owned();
            assert_eq!(auth, l[1].1["authorization"].to_str().unwrap());
            let jwt = auth.strip_prefix("bearer ").unwrap();
            let teile: Vec<&str> = jwt.split('.').collect();
            let k: Value =
                serde_json::from_slice(&URL_SAFE_NO_PAD.decode(teile[0]).unwrap()).unwrap();
            let c: Value =
                serde_json::from_slice(&URL_SAFE_NO_PAD.decode(teile[1]).unwrap()).unwrap();
            assert_eq!(k, json!({"alg": "ES256", "kid": "ABC123DEFG"}));
            assert_eq!(c, json!({"iss": "TEAM123456", "iat": jetzt}));
            UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &oeffentlich)
                .verify(
                    format!("{}.{}", teile[0], teile[1]).as_bytes(),
                    &URL_SAFE_NO_PAD.decode(teile[2]).unwrap(),
                )
                .unwrap();
            auth
        };
        // A new token after 40 minutes.
        apns.senden(&ziel, Ton::Standard, jetzt + TOKEN_SEKUNDEN + 1)
            .await;
        let l = log.lock().unwrap();
        assert_ne!(l[3].1["authorization"].to_str().unwrap(), erste_auth);
    }
}
