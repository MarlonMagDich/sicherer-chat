//! Firebase Cloud Messaging (HTTP v1) for the Android app (BA-14, D-22).
//!
//! The push is a data message with one constant field (`w=1`): no content, sender, chat or
//! mailbox id; the app shows only „Neue Nachricht“. The service account comes from the access
//! entry `fcm-dienstkonto` via `CHAT_FCM_DIENSTKONTO` (the JSON key file Google issues). OAuth:
//! an RS256-signed JWT is exchanged for an access token (cached until shortly before expiry).

use std::sync::{Arc, Mutex};

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{RSA_PKCS1_SHA256, RsaKeyPair};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::push::{Anbieter, Ton, Zukunft, Zustellung};

const SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";
const FCM_BASIS: &str = "https://fcm.googleapis.com";
const GOOGLE_TOKEN: &str = "https://oauth2.googleapis.com/token";
/// Undelivered wake-ups expire with the server's mailboxes (4 days).
const TTL: &str = "345600s";
const MAX_ZIEL: usize = 4096;

#[derive(Deserialize)]
struct Datei {
    project_id: String,
    client_email: String,
    private_key: String,
    #[serde(default)]
    token_uri: Option<String>,
}

/// Service account of the Firebase project.
pub struct Dienstkonto {
    projekt: String,
    email: String,
    schluessel: RsaKeyPair,
    token_uri: String,
}

impl std::fmt::Debug for Dienstkonto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Dienstkonto")
            .field("projekt", &self.projekt)
            .finish_non_exhaustive()
    }
}

impl Dienstkonto {
    /// Reads the JSON key file. Only Google's token endpoint is accepted (tests: `lokal`).
    pub fn lesen(json: &str, lokal: bool) -> Result<Self, String> {
        let d: Datei = serde_json::from_str(json)
            .map_err(|_| "CHAT_FCM_DIENSTKONTO: no service account JSON")?;
        let pem: String = d
            .private_key
            .lines()
            .filter(|l| !l.starts_with("-----"))
            .collect();
        let der = STANDARD
            .decode(pem.trim())
            .map_err(|_| "CHAT_FCM_DIENSTKONTO: private_key not PEM")?;
        let schluessel = RsaKeyPair::from_pkcs8(&der)
            .map_err(|_| "CHAT_FCM_DIENSTKONTO: private_key not an RSA PKCS#8 key")?;
        let token_uri = d.token_uri.unwrap_or_else(|| GOOGLE_TOKEN.into());
        if token_uri != GOOGLE_TOKEN && !(lokal && token_uri.starts_with("http://127.0.0.1:")) {
            return Err("CHAT_FCM_DIENSTKONTO: unexpected token_uri".into());
        }
        let gueltig = |s: &str| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.@".contains(&b))
        };
        if !gueltig(&d.project_id) || !gueltig(&d.client_email) {
            return Err("CHAT_FCM_DIENSTKONTO: project_id/client_email".into());
        }
        Ok(Self {
            projekt: d.project_id,
            email: d.client_email,
            schluessel,
            token_uri,
        })
    }

    /// The signed JWT assertion for the token exchange.
    fn behauptung(&self, jetzt: u64, scope: &str) -> Option<String> {
        let kopf = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#);
        let inhalt = URL_SAFE_NO_PAD.encode(
            json!({
                "iss": self.email,
                "scope": scope,
                "aud": self.token_uri,
                "iat": jetzt,
                "exp": jetzt + 3600,
            })
            .to_string(),
        );
        let text = format!("{kopf}.{inhalt}");
        let mut sig = vec![0; self.schluessel.public_modulus_len()];
        self.schluessel
            .sign(
                &RSA_PKCS1_SHA256,
                &SystemRandom::new(),
                text.as_bytes(),
                &mut sig,
            )
            .ok()?;
        Some(format!("{text}.{}", URL_SAFE_NO_PAD.encode(sig)))
    }
}

pub struct Fcm {
    konto: Arc<Dienstkonto>,
    client: reqwest::Client,
    basis: String,
    /// Access token and its expiry (unix seconds).
    token: Mutex<Option<(String, u64)>>,
}

impl Fcm {
    /// `basis`: FCM endpoint, `None` = Google (tests pass a local fake).
    pub fn neu(konto: Arc<Dienstkonto>, basis: Option<String>) -> Self {
        let basis = basis.unwrap_or_else(|| FCM_BASIS.into());
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default();
        Self {
            konto,
            client,
            basis,
            token: Mutex::new(None),
        }
    }

    async fn zugang(&self, jetzt: u64) -> Option<String> {
        zugang(&self.client, &self.konto, SCOPE, &self.token, jetzt).await
    }

    /// The request body: token plus a constant marker – nothing about the message.
    pub fn nachricht(ziel: &str) -> Value {
        json!({
            "message": {
                "token": ziel,
                "data": { "w": "1" },
                "android": { "priority": "HIGH", "ttl": TTL, "collapse_key": "neu" },
            }
        })
    }
}

/// OAuth access token for `scope` (cached in `cache` until shortly before expiry).
pub(crate) async fn zugang(
    client: &reqwest::Client,
    konto: &Dienstkonto,
    scope: &str,
    cache: &Mutex<Option<(String, u64)>>,
    jetzt: u64,
) -> Option<String> {
    if let Some((t, bis)) = cache.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
        && *bis > jetzt + 60
    {
        return Some(t.clone());
    }
    let body = format!(
        "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion={}",
        konto.behauptung(jetzt, scope)?
    );
    let a = client
        .post(&konto.token_uri)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .ok()?;
    if !a.status().is_success() {
        tracing::warn!(
            status = a.status().as_u16(),
            scope,
            "oauth token exchange rejected"
        );
        return None;
    }
    let v: Value = serde_json::from_slice(&a.bytes().await.ok()?).ok()?;
    let t = v["access_token"].as_str()?.to_owned();
    let dauer = v["expires_in"].as_u64().unwrap_or(3600);
    *cache.lock().unwrap_or_else(|e| e.into_inner()) = Some((t.clone(), jetzt + dauer));
    Some(t)
}

/// FCM registration tokens: URL-safe base64 plus `:`; length well below 4 KiB.
fn token_gueltig(ziel: &str) -> bool {
    (32..=MAX_ZIEL).contains(&ziel.len())
        && ziel
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_:.".contains(&b))
}

impl Anbieter for Fcm {
    fn ziel_pruefen(&self, ziel: &str) -> bool {
        token_gueltig(ziel)
    }

    fn senden<'a>(&'a self, ziel: &'a str, _ton: Ton, jetzt: u64) -> Zukunft<'a> {
        Box::pin(async move {
            if !token_gueltig(ziel) {
                return Zustellung::Abgelaufen;
            }
            let Some(zugang) = self.zugang(jetzt).await else {
                return Zustellung::Fehlgeschlagen;
            };
            let url = format!(
                "{}/v1/projects/{}/messages:send",
                self.basis, self.konto.projekt
            );
            let antwort = self
                .client
                .post(url)
                .bearer_auth(zugang)
                .header("Content-Type", "application/json")
                .body(Self::nachricht(ziel).to_string())
                .send()
                .await;
            let Ok(a) = antwort else {
                return Zustellung::Fehlgeschlagen;
            };
            let status = a.status().as_u16();
            match status {
                200..=299 => Zustellung::Zugestellt,
                // UNREGISTERED (404) or a malformed/foreign token (400 INVALID_ARGUMENT).
                404 => Zustellung::Abgelaufen,
                400 => {
                    let text = a.text().await.unwrap_or_default();
                    if text.contains("UNREGISTERED") || text.contains("registration token") {
                        Zustellung::Abgelaufen
                    } else {
                        Zustellung::Fehlgeschlagen
                    }
                }
                401 | 403 => {
                    *self.token.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    tracing::warn!(status, "fcm rejected the access token");
                    Zustellung::Fehlgeschlagen
                }
                s => {
                    tracing::warn!(status = s, "fcm push rejected");
                    Zustellung::Fehlgeschlagen
                }
            }
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use aws_lc_rs::encoding::AsDer;
    use aws_lc_rs::rsa::KeySize;
    use aws_lc_rs::signature::{KeyPair, RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey};
    use axum::extract::State;
    use axum::http::{HeaderMap, StatusCode, Uri};
    use axum::routing::post;
    use axum::{Json, Router};

    type Log = Arc<Mutex<Vec<(String, String, String)>>>;

    pub(crate) fn konto_json(port: u16) -> (String, Vec<u8>) {
        let k = RsaKeyPair::generate(KeySize::Rsa2048).unwrap();
        let der = AsDer::<aws_lc_rs::encoding::Pkcs8V1Der>::as_der(&k).unwrap();
        let pem = format!(
            "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
            STANDARD.encode(der.as_ref())
        );
        let j = json!({
            "type": "service_account",
            "project_id": "sicherer-chat-test",
            "client_email": "push@sicherer-chat-test.iam.gserviceaccount.com",
            "private_key": pem,
            "token_uri": format!("http://127.0.0.1:{port}/token"),
        });
        (j.to_string(), k.public_key().as_ref().to_vec())
    }

    async fn fake() -> (u16, Log) {
        let log: Log = Arc::default();
        async fn token(State(l): State<Log>, body: String) -> Json<Value> {
            l.lock()
                .unwrap()
                .push(("token".into(), String::new(), body));
            Json(json!({"access_token": "zugang-1", "expires_in": 3599}))
        }
        async fn senden(
            State(l): State<Log>,
            uri: Uri,
            kopf: HeaderMap,
            body: String,
        ) -> StatusCode {
            let p = uri.path().to_owned();
            let auth = kopf["authorization"].to_str().unwrap().to_owned();
            let weg = body.contains("weg");
            l.lock().unwrap().push((p, auth, body));
            if weg {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::OK
            }
        }
        let app = Router::new()
            .route("/token", post(token))
            .fallback(senden)
            .with_state(log.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        (port, log)
    }

    #[test]
    fn nur_google_token_endpunkt() {
        let (j, _) = konto_json(1);
        assert!(Dienstkonto::lesen(&j, false).is_err());
        assert!(Dienstkonto::lesen(&j, true).is_ok());
        assert!(Dienstkonto::lesen("{}", true).is_err());
        let mut v: Value = serde_json::from_str(&j).unwrap();
        v["token_uri"] = json!(GOOGLE_TOKEN);
        assert!(Dienstkonto::lesen(&v.to_string(), false).is_ok());
        v["private_key"] = json!("-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----");
        assert!(Dienstkonto::lesen(&v.to_string(), false).is_err());
    }

    #[test]
    fn tokens_pruefen() {
        assert!(token_gueltig(&format!("dXk:APA91b{}", "A-_".repeat(50))));
        assert!(!token_gueltig("kurz"));
        assert!(!token_gueltig(&format!("{}/../x", "a".repeat(40))));
        assert!(!token_gueltig(&"a".repeat(MAX_ZIEL + 1)));
    }

    /// Review item: the FCM request carries the token and a constant marker only.
    #[tokio::test]
    async fn push_ohne_inhalt_und_token_zwischengespeichert() {
        let (port, log) = fake().await;
        let (j, oeffentlich) = konto_json(port);
        let f = Fcm::neu(
            Arc::new(Dienstkonto::lesen(&j, true).unwrap()),
            Some(format!("http://127.0.0.1:{port}")),
        );
        let ziel = format!("geraet-token:{}", "x".repeat(60));
        let jetzt = 1_800_000_000;
        assert_eq!(
            f.senden(&ziel, Ton::Standard, jetzt).await,
            Zustellung::Zugestellt
        );
        assert_eq!(
            f.senden(&ziel, Ton::Standard, jetzt + 10).await,
            Zustellung::Zugestellt
        );
        let weg = format!("weg:{}", "y".repeat(60));
        assert_eq!(
            f.senden(&weg, Ton::Standard, jetzt + 20).await,
            Zustellung::Abgelaufen
        );

        let log = log.lock().unwrap().clone();
        assert_eq!(log.len(), 4, "one token exchange, three sends");
        // Token exchange: RS256 JWT for the messaging scope, signed with the account key.
        let (_, _, form) = &log[0];
        let jwt = form.split("assertion=").nth(1).unwrap();
        let teile: Vec<&str> = jwt.split('.').collect();
        let inhalt: Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(teile[1]).unwrap()).unwrap();
        assert_eq!(inhalt["scope"], SCOPE);
        assert_eq!(
            inhalt["iss"],
            "push@sicherer-chat-test.iam.gserviceaccount.com"
        );
        assert_eq!(inhalt["exp"], jetzt + 3600);
        UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, &oeffentlich)
            .verify(
                format!("{}.{}", teile[0], teile[1]).as_bytes(),
                &URL_SAFE_NO_PAD.decode(teile[2]).unwrap(),
            )
            .unwrap();
        // The send request, as logged by the fake: exactly token + constant marker.
        let (pfad, auth, body) = &log[1];
        println!("FCM-Anfrage: POST {pfad} {body}");
        assert_eq!(pfad, "/v1/projects/sicherer-chat-test/messages:send");
        assert_eq!(auth, "Bearer zugang-1");
        let v: Value = serde_json::from_str(body).unwrap();
        assert_eq!(
            v,
            json!({"message": {
                "token": ziel,
                "data": {"w": "1"},
                "android": {"priority": "HIGH", "ttl": "345600s", "collapse_key": "neu"},
            }})
        );
        assert!(v["message"].get("notification").is_none());
    }
}
