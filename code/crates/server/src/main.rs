//! Sicherer Chat server: key directory and mailbox relay (from BA-04). BA-02: health and
//! static web build with security headers.

mod statisch;

use std::path::{Path, PathBuf};

use axum::{Json, Router, routing::get};
use serde_json::{Value, json};

/// Runtime configuration from the environment.
struct Konfig {
    /// `CHAT_ADRESSE`, listen address (default `127.0.0.1:8080`).
    adresse: String,
    /// `CHAT_DATEN`, data directory (default `./daten`).
    daten: PathBuf,
    /// `CHAT_WEB`, web build to serve (default `web/dist`).
    web: PathBuf,
}

impl Konfig {
    fn aus_umgebung() -> Self {
        Self {
            adresse: std::env::var("CHAT_ADRESSE").unwrap_or_else(|_| "127.0.0.1:8080".into()),
            daten: std::env::var("CHAT_DATEN")
                .unwrap_or_else(|_| "./daten".into())
                .into(),
            web: std::env::var("CHAT_WEB")
                .unwrap_or_else(|_| "web/dist".into())
                .into(),
        }
    }
}

async fn gesundheit() -> Json<Value> {
    Json(json!({ "ok": true }))
}

fn app(web: &Path) -> Router {
    let api = Router::new().route("/api/gesundheit", get(gesundheit));
    statisch::mit_kopfzeilen(api.merge(statisch::router(web)))
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let konfig = Konfig::aus_umgebung();
    std::fs::create_dir_all(&konfig.daten)?;
    let listener = tokio::net::TcpListener::bind(&konfig.adresse).await?;
    eprintln!("sicherer-chat server on {}", konfig.adresse);
    axum::serve(listener, app(&konfig.web))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn web() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(
            d.path().join("index.html"),
            "<!doctype html><title>t</title>",
        )
        .unwrap();
        std::fs::create_dir(d.path().join("assets")).unwrap();
        std::fs::write(d.path().join("assets/app.abc123.js"), "export {};").unwrap();
        d
    }

    async fn holen(web: &Path, pfad: &str) -> axum::response::Response {
        app(web)
            .oneshot(Request::get(pfad).body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn gesundheit_meldet_ok() {
        let d = web();
        let antwort = holen(d.path(), "/api/gesundheit").await;
        assert_eq!(antwort.status(), StatusCode::OK);
        assert_eq!(antwort.headers()["content-security-policy"], statisch::CSP);
        let body = antwort.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(&body[..], br#"{"ok":true}"#);
    }

    #[tokio::test]
    async fn statisch_mit_kopfzeilen() {
        let d = web();
        for pfad in ["/", "/chat/irgendwo"] {
            let a = holen(d.path(), pfad).await;
            assert_eq!(a.status(), StatusCode::OK, "{pfad}");
            let h = a.headers();
            assert_eq!(h["content-security-policy"], statisch::CSP);
            assert!(
                h["strict-transport-security"]
                    .to_str()
                    .unwrap()
                    .starts_with("max-age=")
            );
            assert_eq!(h["referrer-policy"], "no-referrer");
            assert!(
                h["permissions-policy"]
                    .to_str()
                    .unwrap()
                    .starts_with("camera=(self)")
            );
            assert_eq!(h["cache-control"], "no-cache");
            let body = a.into_body().collect().await.unwrap().to_bytes();
            assert!(body.starts_with(b"<!doctype html>"));
        }
        let a = holen(d.path(), "/assets/app.abc123.js").await;
        assert_eq!(a.status(), StatusCode::OK);
        assert!(
            a.headers()["cache-control"]
                .to_str()
                .unwrap()
                .contains("immutable")
        );
        assert!(
            a.headers()["content-type"]
                .to_str()
                .unwrap()
                .contains("javascript")
        );
    }
}
