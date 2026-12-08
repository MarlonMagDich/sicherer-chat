//! Sicherer Chat server binary: `server` serves; `server einladung` and
//! `server registrierung offen|einladung` are operator commands (see `cli.rs`);
//! `server gesundheit` probes the running server (container healthcheck).

use std::net::SocketAddr;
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
    let argumente: Vec<String> = std::env::args().skip(1).collect();
    if argumente == ["gesundheit"] {
        return match gesundheit_pruefen(&konfig.adresse) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("gesundheit: {e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    if let Some(ergebnis) = server::cli::ausfuehren(&argumente, &konfig) {
        return match ergebnis {
            Ok(ausgabe) => {
                println!("{ausgabe}");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    // Logs: startup, cleanup counts and internal errors only. No access log, no remote
    // addresses (the peer address is used in memory for rate limits only).
    tracing_subscriber::fmt()
        .with_target(false)
        .with_ansi(false)
        .without_time()
        .with_max_level(tracing::Level::INFO)
        .init();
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

/// GET /api/gesundheit on the configured address (no curl in the runtime image).
fn gesundheit_pruefen(adresse: &str) -> Result<(), String> {
    use std::io::{Read, Write};
    let zeit = std::time::Duration::from_secs(3);
    let ziel: SocketAddr = adresse.parse().map_err(|_| "CHAT_ADRESSE is not ip:port")?;
    let ziel = match ziel.ip() {
        ip if ip.is_unspecified() && ip.is_ipv4() => {
            SocketAddr::from(([127, 0, 0, 1], ziel.port()))
        }
        ip if ip.is_unspecified() => SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, ziel.port())),
        _ => ziel,
    };
    let mut s = std::net::TcpStream::connect_timeout(&ziel, zeit).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(zeit)).map_err(|e| e.to_string())?;
    s.write_all(b"GET /api/gesundheit HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .map_err(|e| e.to_string())?;
    let mut antwort = Vec::new();
    s.read_to_end(&mut antwort).map_err(|e| e.to_string())?;
    if antwort.starts_with(b"HTTP/1.1 200") {
        Ok(())
    } else {
        Err("no 200".into())
    }
}

async fn starten(zustand: Zustand) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(&zustand.konfig.adresse).await?;
    tracing::info!("sicherer-chat server on {}", zustand.konfig.adresse);
    server::ablauf::starten(zustand.clone());
    let app = server::app(zustand).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    use super::*;

    async fn holen(pfad: &str) -> axum::response::Response {
        let z = Zustand::neu(
            Konfig::default(),
            server::db::im_speicher().unwrap(),
            Arc::new(SystemUhr),
        );
        server::app(z)
            .oneshot(Request::get(pfad).body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn gesundheit_meldet_ok() {
        let antwort = holen("/api/gesundheit").await;
        assert_eq!(antwort.status(), StatusCode::OK);
        assert_eq!(
            antwort.headers()["content-security-policy"],
            server::statisch::CSP
        );
        assert_eq!(
            antwort.headers()["cache-control"],
            server::statisch::CACHE_API
        );
        let body = antwort.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(&body[..], br#"{"ok":true}"#);
        // Unknown API paths are not stored either.
        let fehlt = holen("/api/gibtsnicht").await;
        assert_eq!(
            fehlt.headers()["cache-control"],
            server::statisch::CACHE_API
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn gesundheit_befehl_prueft_laufenden_server() {
        let z = Zustand::neu(
            Konfig::default(),
            server::db::im_speicher().unwrap(),
            Arc::new(SystemUhr),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = server::app(z).into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, app).await });
        let laeuft = format!("0.0.0.0:{port}");
        let ok = tokio::task::spawn_blocking(move || gesundheit_pruefen(&laeuft));
        assert_eq!(ok.await.unwrap(), Ok(()));
        // Closed port and a bad address fail.
        let frei = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let zu = format!("127.0.0.1:{}", frei.local_addr().unwrap().port());
        drop(frei);
        let fehler = tokio::task::spawn_blocking(move || gesundheit_pruefen(&zu));
        assert!(fehler.await.unwrap().is_err());
        assert!(gesundheit_pruefen("kein-ziel").is_err());
    }

    async fn mit_herkunft(methode: &str, pfad: &str, herkunft: &str) -> axum::response::Response {
        let z = Zustand::neu(
            Konfig::default(),
            server::db::im_speicher().unwrap(),
            Arc::new(SystemUhr),
        );
        server::app(z)
            .oneshot(
                Request::builder()
                    .method(methode)
                    .uri(pfad)
                    .header("origin", herkunft)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn app_herkunft_darf_api_nutzen() {
        for o in server::statisch::APP_HERKUENFTE {
            let a = mit_herkunft("OPTIONS", "/api/konto", o).await;
            assert_eq!(a.status(), StatusCode::NO_CONTENT, "{o}");
            let h = a.headers();
            assert_eq!(h["access-control-allow-origin"], o);
            assert!(
                h["access-control-allow-headers"]
                    .to_str()
                    .unwrap()
                    .contains("authorization")
            );
            assert!(h.get("access-control-allow-credentials").is_none());
            let a = mit_herkunft("GET", "/api/gesundheit", o).await;
            assert_eq!(a.status(), StatusCode::OK);
            assert_eq!(a.headers()["access-control-allow-origin"], o);
            assert_eq!(a.headers()["vary"], "origin");
        }
        // Foreign sites get no CORS headers and no preflight answer.
        for o in [
            "https://boese.example",
            "http://localhost",
            "https://localhost.boese.example",
        ] {
            let a = mit_herkunft("OPTIONS", "/api/konto", o).await;
            assert_ne!(a.status(), StatusCode::NO_CONTENT, "{o}");
            assert!(
                a.headers().get("access-control-allow-origin").is_none(),
                "{o}"
            );
            let a = mit_herkunft("GET", "/api/gesundheit", o).await;
            assert!(
                a.headers().get("access-control-allow-origin").is_none(),
                "{o}"
            );
        }
        // Static files never get CORS headers.
        let a = mit_herkunft("GET", "/", "https://localhost").await;
        assert!(a.headers().get("access-control-allow-origin").is_none());
    }

    #[test]
    fn websocket_herkunft() {
        use axum::http::{HeaderMap, HeaderValue};
        let kopf = |o: Option<&'static str>, host: &'static str| {
            let mut h = HeaderMap::new();
            h.insert("host", HeaderValue::from_static(host));
            if let Some(o) = o {
                h.insert("origin", HeaderValue::from_static(o));
            }
            h
        };
        let erlaubt = server::statisch::herkunft_erlaubt;
        assert!(erlaubt(&kopf(None, "chat.marlonmagdich.de")));
        assert!(erlaubt(&kopf(
            Some("https://chat.marlonmagdich.de"),
            "chat.marlonmagdich.de"
        )));
        assert!(erlaubt(&kopf(
            Some("http://127.0.0.1:5173"),
            "127.0.0.1:5173"
        )));
        assert!(erlaubt(&kopf(
            Some("https://localhost"),
            "chat.marlonmagdich.de"
        )));
        assert!(erlaubt(&kopf(
            Some("capacitor://localhost"),
            "chat.marlonmagdich.de"
        )));
        assert!(!erlaubt(&kopf(
            Some("https://boese.example"),
            "chat.marlonmagdich.de"
        )));
        assert!(!erlaubt(&kopf(Some("null"), "chat.marlonmagdich.de")));
        assert!(!erlaubt(&kopf(
            Some("file://chat.marlonmagdich.de"),
            "chat.marlonmagdich.de"
        )));
    }

    #[tokio::test]
    async fn statisch_mit_kopfzeilen() {
        for (pfad, text) in [
            ("/", "gibt es bald als App für iPhone und Android"),
            ("/impressum", "Angaben gemäß § 5 DDG"),
            ("/datenschutz", "Datenschutz"),
        ] {
            let a = holen(pfad).await;
            assert_eq!(a.status(), StatusCode::OK, "{pfad}");
            let h = a.headers();
            assert_eq!(h["content-security-policy"], server::statisch::CSP);
            assert!(h["content-type"].to_str().unwrap().starts_with("text/html"));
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
                    .starts_with("camera=()")
            );
            assert_eq!(h["cache-control"], server::statisch::CACHE_SONST);
            let body = a.into_body().collect().await.unwrap().to_bytes();
            let body = std::str::from_utf8(&body).unwrap();
            assert!(body.starts_with("<!doctype html>"), "{pfad}");
            assert!(body.contains(text), "{pfad}");
            assert!(body.contains(server::statisch::STIL_PFAD), "{pfad}");
            assert!(!body.contains("<script"), "{pfad}");
        }
        let a = holen(server::statisch::STIL_PFAD).await;
        assert_eq!(a.status(), StatusCode::OK);
        assert_eq!(
            a.headers()["cache-control"],
            server::statisch::CACHE_UNVERAENDERLICH
        );
        assert!(
            a.headers()["content-type"]
                .to_str()
                .unwrap()
                .starts_with("text/css")
        );
        // Old addresses redirect permanently.
        for (alt, neu) in [
            ("/impressum.html", "/impressum"),
            ("/datenschutz.html", "/datenschutz"),
        ] {
            let a = holen(alt).await;
            assert_eq!(a.status(), StatusCode::PERMANENT_REDIRECT, "{alt}");
            assert_eq!(a.headers()["location"], neu);
        }
        // The web client is gone: no assets, service worker, manifest or SPA fallback.
        for pfad in [
            "/assets/app.abc123.js",
            "/sw.js",
            "/manifest.webmanifest",
            "/index.html",
            "/versionen.json",
            "/chat/irgendwo",
        ] {
            let a = holen(pfad).await;
            assert_eq!(a.status(), StatusCode::NOT_FOUND, "{pfad}");
            assert_eq!(
                a.headers()["content-security-policy"],
                server::statisch::CSP
            );
        }
    }
}
