//! BA-20 T04: the core over the built-in Tor client (Arti) to an onion service.
//!
//! The live test needs the Tor network and a local tor whose onion service forwards port 80 to
//! `SC_TEST_ONION_ZIEL` (default `127.0.0.1:18081`); run with
//! `SC_TEST_ONION=<56>.onion cargo test -p klient --test tor -- --ignored --nocapture`.
mod gemeinsam;

use std::sync::{Arc, Mutex};

use gemeinsam::Testserver;
use klient::api::{Api, NeuesGeraet};
use klient::netz::{Methode, Tor, TorPhase, TorStatus, Transport};
use klient::sitzung::anmelden_mit;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn ueber_tor_zum_onion_dienst() {
    let onion = std::env::var("SC_TEST_ONION").expect("SC_TEST_ONION");
    let ziel = std::env::var("SC_TEST_ONION_ZIEL").unwrap_or("127.0.0.1:18081".into());
    let s = Testserver::starten().await;
    s.onion_lauschen(&ziel).await;

    // SC_TEST_TOR_DIR: reuse Arti's state/cache (warm start measurement, T07).
    let verzeichnis = tempfile::tempdir().unwrap();
    let verzeichnis = std::env::var("SC_TEST_TOR_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| verzeichnis.path().to_owned());
    let verlauf: Arc<Mutex<Vec<TorStatus>>> = Arc::default();
    let v = verlauf.clone();
    let tor = Arc::new(
        Tor::neu(
            &onion,
            &verzeichnis,
            Some(Arc::new(move |st| v.lock().unwrap().push(st))),
        )
        .unwrap(),
    );
    let start = std::time::Instant::now();
    let api = Api::neu(tor.clone() as Arc<dyn Transport>);
    let g = api
        .roh(Methode::Get, "/api/gesundheit", None, None)
        .await
        .unwrap();
    assert_eq!(g["ok"], true);
    eprintln!("first request over Tor: {:?}", start.elapsed());
    assert_eq!(tor.status().phase, TorPhase::Bereit);
    assert!(
        verlauf
            .lock()
            .unwrap()
            .iter()
            .any(|s| s.phase == TorPhase::Startet)
    );

    // Registration, challenge login and the relay socket, all over the onion service.
    let kern = kern::sitzung::Sitzung::neu("tora").unwrap();
    let postfach: [u8; 32] = Sha256::digest([9u8; 32]).into();
    let credential = kern.postfachausweis().unwrap();
    let (ed25519, mldsa) = kern.serverschluessel();
    let h = api.herausforderung().await.unwrap();
    let signatur = kern
        .registrierung_signieren(&h, &postfach, &credential)
        .unwrap();
    let neu = NeuesGeraet {
        ed25519,
        mldsa,
        credential,
        postfach,
        signatur,
    };
    api.registrieren("tora", &s.einladung(), &h, &neu, None)
        .await
        .unwrap();
    let t = std::time::Instant::now();
    let sitzung = anmelden_mit(&api, &kern).await.unwrap();
    eprintln!("login (2 requests) over Tor: {:?}", t.elapsed());
    let mut k = api.transport().kanal("/api/ws").await.unwrap();
    k.senden(json!({"id": 0, "typ": "anmelden", "sitzung": sitzung}).to_string())
        .await
        .unwrap();
    let v: Value = serde_json::from_str(&k.empfangen().await.unwrap()).unwrap();
    assert_eq!(v["ok"], true, "{v}");
    let t = std::time::Instant::now();
    k.senden(json!({"id": 1, "typ": "abholen", "ziel": "anfrage"}).to_string())
        .await
        .unwrap();
    let v: Value = serde_json::from_str(&k.empfangen().await.unwrap()).unwrap();
    assert_eq!(v["id"], 1, "{v}");
    eprintln!("relay round trip over Tor: {:?}", t.elapsed());

    // T06: dormant in the background, woken by a push: the next request works over Tor again.
    drop(k);
    tor.ruhen(true);
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    tor.ruhen(false);
    let t = std::time::Instant::now();
    let g = api
        .roh(Methode::Get, "/api/gesundheit", None, None)
        .await
        .unwrap();
    assert_eq!(g["ok"], true);
    eprintln!("request after dormant/wake: {:?}", t.elapsed());

    // Review: the server saw no client IP on the onion path – every counter is an onion key.
    let schluessel = s.z.begrenzer.schluessel_fuer_tests();
    assert!(!schluessel.is_empty());
    assert!(
        schluessel.iter().all(|k| k.starts_with("onion")),
        "{schluessel:?}"
    );
}

/// Review „no clearnet request while Tor is on“: the full core (`Klient::neu`) with Tor on.
/// Its direct server is a canary listener; register, sync and relay must not touch it. Only
/// after the confirmed „Ohne Tor verbinden“ does a request go there. Run under
/// `strace -f -e trace=connect` to see every connection of the process (no port 53 = no DNS).
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn kein_klartext_solange_tor_an() {
    use std::sync::atomic::{AtomicU32, Ordering};
    let onion = std::env::var("SC_TEST_ONION").expect("SC_TEST_ONION");
    let ziel = std::env::var("SC_TEST_ONION_ZIEL").unwrap_or("127.0.0.1:18081".into());
    let s = Testserver::starten().await;
    s.onion_lauschen(&ziel).await;

    let kanarie = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let kanarie_port = kanarie.local_addr().unwrap().port();
    let treffer = Arc::new(AtomicU32::new(0));
    let t = treffer.clone();
    tokio::spawn(async move {
        while let Ok((verbindung, _)) = kanarie.accept().await {
            t.fetch_add(1, Ordering::SeqCst);
            drop(verbindung);
        }
    });
    eprintln!("canary port {kanarie_port}");

    let d = tempfile::tempdir().unwrap();
    let k = klient::Klient::neu(
        format!("http://127.0.0.1:{kanarie_port}"),
        Some(onion),
        d.path().to_string_lossy().into_owned(),
        None,
        None,
        None,
    )
    .unwrap();
    assert!(k.tor_einstellung());
    k.clone()
        .registrieren("klara".into(), s.einladung(), gemeinsam::PASSPHRASE.into())
        .await
        .unwrap();
    k.synchronisieren().await.unwrap();
    assert!(!k.vordergrund().await);
    for _ in 0..200 {
        if k.relais_verbunden_fuer_tests().await {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(k.relais_verbunden_fuer_tests().await);
    assert_eq!(k.tor_status().phase, TorPhase::Bereit);
    assert_eq!(
        treffer.load(Ordering::SeqCst),
        0,
        "direct request while Tor is on"
    );
    let schluessel = s.z.begrenzer.schluessel_fuer_tests();
    assert!(
        schluessel.iter().all(|k| k.starts_with("onion")),
        "{schluessel:?}"
    );

    // Only after the explicit confirmation the direct path is used.
    k.ohne_tor_verbinden().await;
    assert_eq!(k.tor_status().phase, TorPhase::Aus);
    let _ = k.synchronisieren().await;
    assert!(treffer.load(Ordering::SeqCst) >= 1);
    eprintln!(
        "KANARIE_NACH_BESTAETIGUNG {}",
        treffer.load(Ordering::SeqCst)
    );
}

#[test]
fn falsche_onion_adresse_abgelehnt() {
    let d = tempfile::tempdir().unwrap();
    assert!(Tor::neu("chat.marlonmagdich.de", d.path(), None).is_err());
}
