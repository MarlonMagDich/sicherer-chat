//! BA-20 T06: relay socket across background/foreground and push wake-up (any transport; the
//! Tor path uses the same calls, see `tests/tor.rs`).
mod gemeinsam;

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

    g.k.clone().hintergrund().await;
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
