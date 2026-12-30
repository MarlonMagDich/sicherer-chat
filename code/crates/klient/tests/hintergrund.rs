//! BA-20 T06: relay socket across background/foreground and push wake-up (any transport; the
//! Tor path uses the same calls, see `tests/tor.rs`).
mod gemeinsam;

use std::sync::atomic::Ordering;
use std::time::Duration;

use gemeinsam::Testserver;

async fn warten_bis_verbunden(k: &klient::Klient, soll: bool) -> bool {
    for _ in 0..100 {
        if k.relais_verbunden_fuer_tests().await == soll {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

#[tokio::test(flavor = "multi_thread")]
async fn relais_im_hintergrund_zu_im_vordergrund_wieder_offen() {
    let s = Testserver::starten().await;
    let g = s.konto("anna").await;
    // Foreground: the background loop keeps the relay open.
    assert!(!g.k.vordergrund().await);
    assert!(warten_bis_verbunden(&g.k, true).await);

    g.k.clone().hintergrund(20).await;
    assert!(warten_bis_verbunden(&g.k, false).await);

    // Push wake-up in the background: fetches and closes the socket again.
    g.k.geweckt().await.unwrap();
    assert!(!g.k.relais_verbunden_fuer_tests().await);

    assert!(!g.k.vordergrund().await, "15 min lock: still unlocked");
    assert!(warten_bis_verbunden(&g.k, true).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn geweckt_gesperrt_tut_nichts() {
    let s = Testserver::starten().await;
    let g = s.konto("ben").await;
    g.k.sperren().await;
    g.k.geweckt().await.unwrap();
    assert!(!g.k.relais_verbunden_fuer_tests().await);
}

/// A connect under way while the app locks must not leave an open socket behind (BA-33 R).
#[tokio::test(flavor = "multi_thread")]
async fn sperren_verwirft_laufenden_verbindungsaufbau() {
    let s = Testserver::starten().await;
    let (g, _, netz) = s.konto_beobachtet("cora").await;
    assert!(warten_bis_verbunden(&g.k, true).await);
    netz.kanal_anhalten.store(true, Ordering::SeqCst);
    g.k.relais_trennen_fuer_tests().await;
    assert!(!g.k.vordergrund().await);
    for _ in 0..200 {
        if netz.kanal_wartet.load(Ordering::SeqCst) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        netz.kanal_wartet.load(Ordering::SeqCst),
        "connect under way"
    );

    g.k.sperren().await;
    netz.kanal_anhalten.store(false, Ordering::SeqCst);
    for _ in 0..50 {
        assert!(!g.k.relais_verbunden_fuer_tests().await, "open after lock");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// FE-11: what the outbox still sends in the background must not leave the socket open (the
/// server would count the device as online and send no push).
#[tokio::test(flavor = "multi_thread")]
async fn ausgang_im_hintergrund_schliesst_verbindung() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let qr = anna.k.eigener_kontakt_qr().await.unwrap();
    let chat = bert.k.kontakt_qr_scannen(qr, false).await.unwrap().gruppe;
    bert.k.clone().hintergrund(20).await;
    let vorher = bert.k.einwuerfe_fuer_tests();
    bert.k
        .senden_im_hintergrund(chat, "Hallo".into(), false)
        .await
        .unwrap();
    for _ in 0..200 {
        if bert.k.einwuerfe_fuer_tests() > vorher {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(bert.k.einwuerfe_fuer_tests() > vorher, "message sent");
    assert!(
        warten_bis_verbunden(&bert.k, false).await,
        "socket left open"
    );
}

/// FE-11: a connect under way while the app goes to the background is closed again.
#[tokio::test(flavor = "multi_thread")]
async fn hintergrund_schliesst_laufenden_verbindungsaufbau() {
    let s = Testserver::starten().await;
    let (g, _, netz) = s.konto_beobachtet("dora").await;
    assert!(warten_bis_verbunden(&g.k, true).await);
    netz.kanal_anhalten.store(true, Ordering::SeqCst);
    g.k.relais_trennen_fuer_tests().await;
    assert!(!g.k.vordergrund().await);
    for _ in 0..200 {
        if netz.kanal_wartet.load(Ordering::SeqCst) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        netz.kanal_wartet.load(Ordering::SeqCst),
        "connect under way"
    );

    g.k.clone().hintergrund(20).await;
    netz.kanal_anhalten.store(false, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        warten_bis_verbunden(&g.k, false).await,
        "open in background"
    );
}
