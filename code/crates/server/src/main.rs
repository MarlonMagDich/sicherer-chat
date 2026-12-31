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
    // Onion path (BA-20): only the tor container reaches this port; no peer address is attached,
    // so no client IP exists there (the TCP peer would only be the tor container anyway).
    let onion = match &zustand.konfig.onion_adresse {
        Some(a) => {
            let l = tokio::net::TcpListener::bind(a).await?;
            tracing::info!("onion path on {a}");
            let app = server::app(zustand.clone())
                .layer(axum::Extension(server::begrenzung::Onion))
                .into_make_service();
            Some(tokio::spawn(async move {
                axum::serve(l, app)
                    .with_graceful_shutdown(async {
                        let _ = tokio::signal::ctrl_c().await;
                    })
                    .await
            }))
        }
        None => None,
    };
    let app = server::app(zustand).into_make_service_with_connect_info::<SocketAddr>();
    let ergebnis = axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await;
    if let Some(o) = onion {
        o.abort();
    }
    ergebnis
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

    fn zustand() -> Zustand {
        let conn = server::db::im_speicher().unwrap();
        Zustand::neu(Konfig::default(), conn, Arc::new(SystemUhr))
    }

    /// Status and body of the health check; the headers are the same in every case.
    async fn gesundheit(z: &Zustand) -> (StatusCode, String) {
        let anfrage = Request::get("/api/gesundheit").body(Body::empty()).unwrap();
        let antwort = server::app(z.clone()).oneshot(anfrage).await.unwrap();
        let kopf = antwort.headers();
        assert_eq!(kopf["content-security-policy"], server::statisch::CSP);
        assert_eq!(kopf["cache-control"], server::statisch::CACHE_API);
        assert_eq!(kopf["content-type"], "application/json");
        let status = antwort.status();
        let body = antwort.into_body().collect().await.unwrap().to_bytes();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    fn gesund() -> (StatusCode, String) {
        (StatusCode::OK, r#"{"ok":true}"#.into())
    }

    fn krank() -> (StatusCode, String) {
        (StatusCode::SERVICE_UNAVAILABLE, r#"{"ok":false}"#.into())
    }

    #[tokio::test]
    async fn gesundheit_liest_die_datenbank() {
        let z = zustand();
        z.db().execute_batch("DELETE FROM einstellungen").unwrap();
        assert_eq!(gesundheit(&z).await, gesund());
        z.db().execute_batch("DROP TABLE einstellungen").unwrap();
        assert_eq!(gesundheit(&z).await, krank());
    }

    /// The 503 carries exactly the headers of the 200 (only the body length differs).
    #[tokio::test]
    async fn gesundheit_kopfzeilen_gleich() {
        let z = zustand();
        let mut kopfzeilen = Vec::new();
        for status in [StatusCode::OK, StatusCode::SERVICE_UNAVAILABLE] {
            let anfrage = Request::get("/api/gesundheit").body(Body::empty()).unwrap();
            let antwort = server::app(z.clone()).oneshot(anfrage).await.unwrap();
            assert_eq!(antwort.status(), status);
            let mut kopf = antwort.headers().clone();
            kopf.remove("content-length");
            let cache = kopf["cache-control"].to_str().unwrap();
            assert!(cache.split(", ").any(|w| w == "no-store"), "{cache}");
            kopfzeilen.push(kopf);
            let _ = z.db().execute_batch("DROP TABLE einstellungen");
        }
        assert_eq!(kopfzeilen[0], kopfzeilen[1]);
    }

    #[tokio::test]
    async fn gesundheit_trotz_vergifteter_sperre() {
        let z = zustand();
        let z2 = z.clone();
        let panik = std::thread::spawn(move || {
            let _sperre = z2.db();
            panic!("poisons the lock on purpose");
        });
        assert!(panik.join().is_err());
        assert_eq!(gesundheit(&z).await, gesund());
    }

    /// Single-threaded runtime: a blocking wait would also stop the timer task.
    #[tokio::test]
    async fn gesundheit_wartet_begrenzt_auf_die_sperre() {
        use std::time::{Duration, Instant};
        let z = zustand();
        let (gesperrt, warten) = tokio::sync::oneshot::channel();
        let (freigeben, frei) = std::sync::mpsc::channel::<()>();
        let z2 = z.clone();
        let halter = std::thread::spawn(move || {
            let _sperre = z2.db();
            gesperrt.send(()).unwrap();
            // Released by itself, so a blocking handler fails the test instead of hanging it.
            let _ = frei.recv_timeout(Duration::from_secs(5));
        });
        warten.await.unwrap();
        let start = Instant::now();
        let nebenher = async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            start.elapsed()
        };
        let (antwort, nebenher) = tokio::join!(gesundheit(&z), nebenher);
        let dauer = start.elapsed();
        assert_eq!(antwort, krank());
        assert!(dauer >= Duration::from_secs(2), "{dauer:?}");
        assert!(dauer < Duration::from_millis(2900), "{dauer:?}");
        assert!(nebenher < Duration::from_secs(1), "{nebenher:?}");
        let _ = freigeben.send(());
        halter.join().unwrap();
        assert_eq!(gesundheit(&z).await, gesund());
    }

    /// Another process locks the database file. Rollback journal, because WAL readers do not
    /// wait for a writer. Single-threaded runtime as above.
    #[tokio::test]
    async fn gesundheit_wartet_begrenzt_auf_die_dateisperre() {
        use std::time::{Duration, Instant};
        let ordner = tempfile::tempdir().unwrap();
        let pfad = ordner.path().join("chat.db");
        let conn = server::db::oeffnen(&pfad).unwrap();
        conn.execute_batch("PRAGMA journal_mode = DELETE").unwrap();
        let z = Zustand::neu(Konfig::default(), conn, Arc::new(SystemUhr));
        let fremd = rusqlite::Connection::open(&pfad).unwrap();
        fremd.execute_batch("BEGIN EXCLUSIVE").unwrap();
        let start = Instant::now();
        let nebenher = async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            start.elapsed()
        };
        let (antwort, nebenher) = tokio::join!(gesundheit(&z), nebenher);
        let dauer = start.elapsed();
        assert_eq!(antwort, krank());
        assert!(dauer >= Duration::from_secs(2), "{dauer:?}");
        assert!(dauer < Duration::from_millis(2900), "{dauer:?}");
        assert!(nebenher < Duration::from_secs(1), "{nebenher:?}");
        fremd.execute_batch("COMMIT").unwrap();
        assert_eq!(gesundheit(&z).await, gesund());
        // All other queries still wait for a lock as before.
        let warten: i64 = z
            .db()
            .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
            .unwrap();
        assert_eq!(warten, 5000);
    }

    #[tokio::test]
    async fn keine_tor_vorgabe_mehr() {
        // D-34: Tor is always on in the apps; the BA-20 flag endpoint is gone (old builds
        // ignore the failed request and stay on Tor).
        let antwort = holen("/api/app").await;
        assert_eq!(antwort.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn gesundheit_befehl_prueft_laufenden_server() {
        let z = zustand();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = server::app(z.clone()).into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, app).await });
        let laeuft = format!("0.0.0.0:{port}");
        let ziel = laeuft.clone();
        let ok = tokio::task::spawn_blocking(move || gesundheit_pruefen(&ziel));
        assert_eq!(ok.await.unwrap(), Ok(()));
        // Running server with a broken database fails (D-45).
        z.db().execute_batch("DROP TABLE einstellungen").unwrap();
        let kaputt = tokio::task::spawn_blocking(move || gesundheit_pruefen(&laeuft));
        assert_eq!(kaputt.await.unwrap(), Err("no 200".into()));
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
    async fn keine_cors_fuer_browser() {
        // BA-17 T04: native clients only – no origin gets CORS headers or a preflight answer,
        // including the former Capacitor shells.
        for o in [
            "https://localhost",
            "capacitor://localhost",
            "https://chat.marlonmagdich.de",
            "https://boese.example",
        ] {
            let a = mit_herkunft("OPTIONS", "/api/konto", o).await;
            assert_ne!(a.status(), StatusCode::NO_CONTENT, "{o}");
            assert!(
                a.headers().get("access-control-allow-origin").is_none(),
                "{o}"
            );
            let a = mit_herkunft("GET", "/api/gesundheit", o).await;
            assert_eq!(a.status(), StatusCode::OK, "{o}");
            assert!(
                a.headers().get("access-control-allow-origin").is_none(),
                "{o}"
            );
        }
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
        for o in [
            "https://chat.marlonmagdich.de",
            "http://127.0.0.1:5173",
            "https://localhost",
            "capacitor://localhost",
            "https://boese.example",
            "null",
        ] {
            assert!(!erlaubt(&kopf(Some(o), "chat.marlonmagdich.de")), "{o}");
        }
    }

    /// FE-15: the systems open invite links in the apps only with these two files.
    #[tokio::test]
    async fn zuordnung_der_apps() {
        let lesen = |a: axum::response::Response| async {
            assert_eq!(a.status(), StatusCode::OK);
            assert_eq!(a.headers()["content-type"], "application/json");
            let b = a.into_body().collect().await.unwrap().to_bytes();
            serde_json::from_slice::<serde_json::Value>(&b).unwrap()
        };
        let v = lesen(holen("/.well-known/assetlinks.json").await).await;
        assert_eq!(v[0]["target"]["package_name"], "de.marlonmagdich.chat");
        let apple = "/.well-known/apple-app-site-association";
        assert_eq!(holen(apple).await.status(), StatusCode::NOT_FOUND);
        let z = Zustand::neu(
            Konfig {
                apple_apps: vec!["TEAM123456.de.marlonmagdich.chat".into()],
                ..Konfig::default()
            },
            server::db::im_speicher().unwrap(),
            Arc::new(SystemUhr),
        );
        let app = server::app(z);
        let holen_von = |host: &str, pfad: &str| {
            let r = Request::get(pfad).header("host", host).body(Body::empty());
            app.clone().oneshot(r.unwrap())
        };
        let uebergabe = server::statisch::UEBERGABE_HOST;
        for host in ["chat.marlonmagdich.de", uebergabe] {
            let a = holen_von(host, apple).await.unwrap();
            let d = &lesen(a).await["applinks"]["details"][0];
            assert_eq!(d["appIDs"][0], "TEAM123456.de.marlonmagdich.chat");
            assert_eq!(d["components"][0]["/"], "/einladung");
            assert_eq!(d["components"][1]["#"], "kontakt=*");
        }
        // The handoff host only leads back to the invitation page; no pages, no API.
        let a = holen_von(uebergabe, "/einladung").await.unwrap();
        assert_eq!(a.status(), StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(
            a.headers()["location"],
            "https://chat.marlonmagdich.de/einladung?app=fehlt"
        );
        for pfad in ["/", "/impressum", "/api/gesundheit"] {
            let a = holen_von(uebergabe, pfad).await.unwrap();
            assert_eq!(a.status(), StatusCode::NOT_FOUND, "{pfad}");
        }
    }

    #[tokio::test]
    async fn statisch_mit_kopfzeilen() {
        for (pfad, text) in [
            ("/", "gibt es als App für iPhone"),
            ("/einladung", "Du bist zu mmd. chat eingeladen"),
            ("/impressum", "Angaben gemäß § 5 DDG"),
            ("/datenschutz", "Datenschutz"),
            ("/nutzungsbedingungen", "Null Toleranz"),
        ] {
            let a = holen(pfad).await;
            assert_eq!(a.status(), StatusCode::OK, "{pfad}");
            let h = a.headers();
            let skript = matches!(pfad, "/" | "/einladung");
            assert_eq!(
                h["content-security-policy"],
                if skript {
                    server::statisch::CSP_SKRIPT
                } else {
                    server::statisch::CSP
                }
            );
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
            let eigenes = format!("<script src=\"{}\" defer>", server::statisch::SKRIPT_PFAD);
            assert_eq!(body.matches("<script").count(), skript as usize, "{pfad}");
            assert_eq!(body.contains(&eigenes), skript, "{pfad}");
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
        let a = holen(server::statisch::SKRIPT_PFAD).await;
        assert_eq!(a.status(), StatusCode::OK);
        assert_eq!(
            a.headers()["cache-control"],
            server::statisch::CACHE_UNVERAENDERLICH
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
