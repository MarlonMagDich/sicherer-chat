//! BA-21: attestation at registration and pairing, device confirmation levels, notice when a
//! contact adds a device.

mod gemeinsam;

use gemeinsam::Testserver;

async fn kontakt(a: &gemeinsam::Geraet, b: &gemeinsam::Geraet) -> String {
    let qr = a.k.eigener_kontakt_qr().await.unwrap();
    let k = b.k.kontakt_qr_scannen(qr, false).await.unwrap();
    a.k.eingang_abholen().await.unwrap();
    k.gruppe
}

#[tokio::test(flavor = "multi_thread")]
async fn kontakt_sieht_neues_geraet() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    let a = anna.k.clone();
    a.synchronisieren().await.unwrap();
    let k = a.kontakte().await.unwrap();
    assert!(!k.iter().find(|k| k.gruppe == chat).unwrap().neues_geraet);

    let _bert2 = s.koppeln(&bert.k).await;
    a.synchronisieren().await.unwrap();
    let k = a.kontakte().await.unwrap();
    let k = k.iter().find(|k| k.gruppe == chat).unwrap();
    assert!(k.neues_geraet, "{k:?}");
    assert_eq!(k.geraete, 2);
    assert!(!k.pausiert);
    let k = a.neues_geraet_gesehen(chat.clone()).await.unwrap();
    assert!(!k.neues_geraet);
}
