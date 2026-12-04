//! Sicherer Chat server binary: `server` serves; `server einladung` and
//! `server registrierung offen|einladung` are operator commands (see `cli.rs`).

use std::sync::Arc;

use server::{Konfig, SystemUhr, Zustand};

#[tokio::main]
async fn main() -> std::process::ExitCode {
    let konfig = match Konfig::aus_umgebung() {
        Ok(k) => k,
        Err(e) => {
            eprintln!("configuration: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    let zustand = match Zustand::oeffnen(konfig.clone(), Arc::new(SystemUhr)) {
        Ok(z) => z,
        Err(e) => {
            eprintln!("{e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    if let Err(e) = starten(zustand).await {
        eprintln!("server: {e}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

async fn starten(zustand: Zustand) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(&zustand.konfig.adresse).await?;
    eprintln!("sicherer-chat server on {}", zustand.konfig.adresse);
    server::ablauf::starten(zustand.clone());
    let web = zustand.konfig.web.clone();
    axum::serve(listener, server::app(zustand, &web))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    use super::*;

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
        let z = Zustand::neu(
            Konfig::default(),
            server::db::im_speicher().unwrap(),
            Arc::new(SystemUhr),
        );
        server::app(z, web)
            .oneshot(Request::get(pfad).body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn gesundheit_meldet_ok() {
        let d = web();
        let antwort = holen(d.path(), "/api/gesundheit").await;
        assert_eq!(antwort.status(), StatusCode::OK);
        assert_eq!(
            antwort.headers()["content-security-policy"],
            server::statisch::CSP
        );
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
            assert_eq!(h["content-security-policy"], server::statisch::CSP);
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
