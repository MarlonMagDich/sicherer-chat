//! Google Play Integrity (BA-21, D-27): verifies the integrity token an Android app gets from
//! the Play Integrity API (standard request).
//!
//! The server decrypts and verifies the token through Google
//! (`POST https://playintegrity.googleapis.com/v1/{package}:decodeIntegrityToken`) with a
//! service account (access entry `play-integrity`, field `json`, via
//! `CHAT_PLAY_INTEGRITY_DIENSTKONTO`, the JSON key file; OAuth scope `playintegrity`) and checks
//! the verdict ([`urteil_pruefen`]):
//! - `requestDetails`: package = ours, `requestHash` (or classic `nonce`) = base64url(no pad) of
//!   SHA-256(registration/pairing message) – the message contains the server challenge, so the
//!   token is fresh and bound to the device keys; timestamp at most 10 minutes old.
//! - `appIntegrity`: `PLAY_RECOGNIZED`, package = ours, signing certificate one of the configured
//!   SHA-256 digests (if configured). Anything else (re-signed, modified, unknown app) is refused.
//! - `deviceIntegrity`: `MEETS_DEVICE_INTEGRITY`/`MEETS_STRONG_INTEGRITY` → [`Stufe::Geprueft`];
//!   otherwise (rooted, emulator, only basic integrity) → [`Stufe::Warnung`] („Gerät mit
//!   Warnung“).
//!
//! Only the resulting level is stored in the device record.

use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};

use super::Stufe;
use crate::fcm::{Dienstkonto, zugang};

const SCOPE: &str = "https://www.googleapis.com/auth/playintegrity";
const BASIS: &str = "https://playintegrity.googleapis.com";
/// Maximum age of a verdict.
pub const MAX_ALTER_MS: u64 = 10 * 60 * 1000;
/// Integrity tokens are a few KiB (JWE).
pub const MAX_TOKEN: usize = 16 * 1024;

/// What the verdict must match.
#[derive(Debug, Clone)]
pub struct Regeln {
    /// Android package name.
    pub paket: String,
    /// Accepted signing certificate SHA-256 digests (base64url, as Google reports them); empty =
    /// not checked (Play App Signing key unknown yet).
    pub zertifikate: Vec<String>,
}

pub struct PlayIntegrity {
    konto: Arc<Dienstkonto>,
    client: reqwest::Client,
    basis: String,
    regeln: Regeln,
    token: Mutex<Option<(String, u64)>>,
}

impl std::fmt::Debug for PlayIntegrity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlayIntegrity")
            .field("paket", &self.regeln.paket)
            .finish_non_exhaustive()
    }
}

impl PlayIntegrity {
    /// `basis`: API endpoint, `None` = Google (tests pass a local fake).
    pub fn neu(konto: Arc<Dienstkonto>, regeln: Regeln, basis: Option<String>) -> Self {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default();
        Self {
            konto,
            client,
            basis: basis.unwrap_or_else(|| BASIS.into()),
            regeln,
            token: Mutex::new(None),
        }
    }

    /// Decodes `token` through Google and checks the verdict for `anfrage` (SHA-256 of the
    /// signed message) at `jetzt_ms`.
    pub async fn pruefen(
        &self,
        token: &str,
        anfrage: &[u8; 32],
        jetzt_ms: u64,
    ) -> Result<Stufe, &'static str> {
        if token.is_empty()
            || token.len() > MAX_TOKEN
            || !token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.=".contains(&b))
        {
            return Err("token");
        }
        let zugang = zugang(
            &self.client,
            &self.konto,
            SCOPE,
            &self.token,
            jetzt_ms / 1000,
        )
        .await
        .ok_or("oauth")?;
        let a = self
            .client
            .post(format!(
                "{}/v1/{}:decodeIntegrityToken",
                self.basis, self.regeln.paket
            ))
            .bearer_auth(zugang)
            .header("Content-Type", "application/json")
            .body(json!({ "integrity_token": token }).to_string())
            .send()
            .await
            .map_err(|_| "google")?;
        if !a.status().is_success() {
            tracing::warn!(
                status = a.status().as_u16(),
                "play integrity decode rejected"
            );
            return Err("google");
        }
        let v: Value = serde_json::from_slice(&a.bytes().await.map_err(|_| "google")?)
            .map_err(|_| "google")?;
        urteil_pruefen(&v["tokenPayloadExternal"], &self.regeln, anfrage, jetzt_ms)
    }
}

/// Checks a decoded verdict (`tokenPayloadExternal`).
pub fn urteil_pruefen(
    u: &Value,
    r: &Regeln,
    anfrage: &[u8; 32],
    jetzt_ms: u64,
) -> Result<Stufe, &'static str> {
    let anf = &u["requestDetails"];
    if anf["requestPackageName"].as_str() != Some(&r.paket) {
        return Err("paket");
    }
    let erwartet = URL_SAFE_NO_PAD.encode(anfrage);
    let gebunden = [&anf["requestHash"], &anf["nonce"]]
        .iter()
        .any(|w| w.as_str().map(|s| s.trim_end_matches('=')) == Some(erwartet.as_str()));
    if !gebunden {
        return Err("anfrage");
    }
    // Google sends the timestamp as a decimal string (int64 in JSON).
    let zeit = match &anf["timestampMillis"] {
        Value::String(s) => s.parse::<u64>().ok(),
        w => w.as_u64(),
    }
    .ok_or("zeit")?;
    if zeit + MAX_ALTER_MS < jetzt_ms || zeit > jetzt_ms + 60_000 {
        return Err("zeit");
    }
    let app = &u["appIntegrity"];
    if app["appRecognitionVerdict"].as_str() != Some("PLAY_RECOGNIZED") {
        return Err("app");
    }
    if app["packageName"].as_str() != Some(&r.paket) {
        return Err("paket");
    }
    if !r.zertifikate.is_empty() {
        let passt = app["certificateSha256Digest"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .any(|d| r.zertifikate.iter().any(|z| z == d));
        if !passt {
            return Err("zertifikat");
        }
    }
    let geraet = u["deviceIntegrity"]["deviceRecognitionVerdict"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .any(|v| v == "MEETS_DEVICE_INTEGRITY" || v == "MEETS_STRONG_INTEGRITY");
    Ok(if geraet {
        Stufe::Geprueft
    } else {
        Stufe::Warnung
    })
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderMap, Uri};
    use axum::routing::post;
    use axum::{Json, Router};

    use super::*;
    use crate::fcm::tests::konto_json;
    use crate::hash;

    const PAKET: &str = "de.marlonmagdich.chat";
    const JETZT: u64 = 1_796_000_000_000;

    fn regeln() -> Regeln {
        Regeln {
            paket: PAKET.into(),
            zertifikate: vec!["c2lnbmllcnQ".into()],
        }
    }

    fn urteil(anfrage: &[u8; 32], geraet: &[&str]) -> Value {
        json!({
            "requestDetails": {
                "requestPackageName": PAKET,
                "requestHash": URL_SAFE_NO_PAD.encode(anfrage),
                "timestampMillis": (JETZT - 5_000).to_string(),
            },
            "appIntegrity": {
                "appRecognitionVerdict": "PLAY_RECOGNIZED",
                "packageName": PAKET,
                "certificateSha256Digest": ["c2lnbmllcnQ"],
                "versionCode": "1",
            },
            "deviceIntegrity": { "deviceRecognitionVerdict": geraet },
            "accountDetails": { "appLicensingVerdict": "LICENSED" },
        })
    }

    #[test]
    fn urteile() {
        let a = hash(b"nachricht");
        let r = regeln();
        let ok = urteil(&a, &["MEETS_DEVICE_INTEGRITY"]);
        assert_eq!(urteil_pruefen(&ok, &r, &a, JETZT), Ok(Stufe::Geprueft));
        // Rooted / emulator: accepted with warning.
        for g in [&["MEETS_BASIC_INTEGRITY"][..], &[]] {
            assert_eq!(
                urteil_pruefen(&urteil(&a, g), &r, &a, JETZT),
                Ok(Stufe::Warnung)
            );
        }
        // Other message (other challenge or keys).
        assert_eq!(
            urteil_pruefen(&ok, &r, &hash(b"anders"), JETZT),
            Err("anfrage")
        );
        // Too old, from the future.
        assert_eq!(
            urteil_pruefen(&ok, &r, &a, JETZT + MAX_ALTER_MS),
            Err("zeit")
        );
        assert_eq!(urteil_pruefen(&ok, &r, &a, JETZT - 70_000), Err("zeit"));
        let mut v = ok.clone();
        v["appIntegrity"]["appRecognitionVerdict"] = json!("UNRECOGNIZED_VERSION");
        assert_eq!(urteil_pruefen(&v, &r, &a, JETZT), Err("app"));
        let mut v = ok.clone();
        v["appIntegrity"]["certificateSha256Digest"] = json!(["YW5kZXJz"]);
        assert_eq!(urteil_pruefen(&v, &r, &a, JETZT), Err("zertifikat"));
        let mut v = ok.clone();
        v["requestDetails"]["requestPackageName"] = json!("com.fremd");
        assert_eq!(urteil_pruefen(&v, &r, &a, JETZT), Err("paket"));
        assert_eq!(urteil_pruefen(&json!({}), &r, &a, JETZT), Err("paket"));
    }

    #[tokio::test]
    async fn ueber_google_api() {
        type Log = Arc<Mutex<Vec<(String, String, String)>>>;
        let log: Log = Arc::default();
        let a = hash(b"registrierung");
        let antwort = json!({ "tokenPayloadExternal": urteil(&a, &["MEETS_DEVICE_INTEGRITY"]) });
        async fn token(_: String) -> Json<Value> {
            Json(json!({"access_token": "zugang-pi", "expires_in": 3599}))
        }
        let app = Router::new().route("/token", post(token)).fallback({
            let log = log.clone();
            move |uri: Uri, kopf: HeaderMap, body: String| async move {
                log.lock().unwrap().push((
                    uri.path().to_owned(),
                    kopf["authorization"].to_str().unwrap().to_owned(),
                    body,
                ));
                Json(antwort)
            }
        });
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        let (j, _) = konto_json(port);
        let pi = PlayIntegrity::neu(
            Arc::new(Dienstkonto::lesen(&j, true).unwrap()),
            regeln(),
            Some(format!("http://127.0.0.1:{port}")),
        );
        assert_eq!(
            pi.pruefen("eyJ.a-b_c", &a, JETZT).await,
            Ok(Stufe::Geprueft)
        );
        assert_eq!(pi.pruefen("kein token!", &a, JETZT).await, Err("token"));
        let l = log.lock().unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].0, format!("/v1/{PAKET}:decodeIntegrityToken"));
        assert_eq!(l[0].1, "Bearer zugang-pi");
        assert_eq!(l[0].2, r#"{"integrity_token":"eyJ.a-b_c"}"#);
    }
}
