//! Sicherer Chat server: key directory and mailbox relay (from BA-04). BA-02: health only.

use std::path::PathBuf;

use axum::{Json, Router, routing::get};
use serde_json::{Value, json};

/// Runtime configuration from the environment.
struct Konfig {
    /// `CHAT_ADRESSE`, listen address (default `127.0.0.1:8080`).
    adresse: String,
    /// `CHAT_DATEN`, data directory (default `./daten`).
    daten: PathBuf,
}

impl Konfig {
    fn aus_umgebung() -> Self {
        Self {
            adresse: std::env::var("CHAT_ADRESSE").unwrap_or_else(|_| "127.0.0.1:8080".into()),
            daten: std::env::var("CHAT_DATEN")
                .unwrap_or_else(|_| "./daten".into())
                .into(),
        }
    }
}

async fn gesundheit() -> Json<Value> {
    Json(json!({ "ok": true }))
}

fn app() -> Router {
    Router::new().route("/api/gesundheit", get(gesundheit))
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let konfig = Konfig::aus_umgebung();
    std::fs::create_dir_all(&konfig.daten)?;
    let listener = tokio::net::TcpListener::bind(&konfig.adresse).await?;
    eprintln!("sicherer-chat server on {}", konfig.adresse);
    axum::serve(listener, app())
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

    #[tokio::test]
    async fn gesundheit_meldet_ok() {
        let antwort = app()
            .oneshot(Request::get("/api/gesundheit").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(antwort.status(), StatusCode::OK);
        let body = antwort.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(&body[..], br#"{"ok":true}"#);
    }
}
