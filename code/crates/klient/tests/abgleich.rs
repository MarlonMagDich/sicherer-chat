//! BA-19: own devices – pairing snapshot, own-device Welcomes, sync items, removal.
mod gemeinsam;

use std::sync::Arc;

use gemeinsam::{Geraet, PASSPHRASE, Testserver};
use klient::Klient;
use klient::kontakte::Kontaktzustand;

/// Pairs a new device to the account of `alt`; returns it after the chats were extended.
pub async fn koppeln(s: &Testserver, alt: &Arc<Klient>) -> Geraet {
    let neu = s.geraet();
    let qr = neu.k.kopplung_starten().unwrap();
    let a = tokio::spawn({
        let alt = alt.clone();
        async move { alt.geraet_koppeln(qr).await }
    });
    assert!(neu.k.kopplung_abwarten().await.unwrap());
    neu.k
        .clone()
        .kopplung_abschliessen(PASSPHRASE.into())
        .await
        .unwrap();
    a.await.unwrap().unwrap();
    neu
}

#[tokio::test(flavor = "multi_thread")]
async fn zweites_geraet_bekommt_chats_und_nachrichten() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let (a, b) = (anna.k.clone(), bert.k.clone());
    let qr = a.eigener_kontakt_qr().await.unwrap();
    let chat = b.kontakt_qr_scannen(qr, false).await.unwrap().gruppe;
    a.eingang_abholen().await.unwrap();

    let anna2 = koppeln(&s, &a).await;
    let a2 = anna2.k.clone();
    a2.synchronisieren().await.unwrap();
    // Contact (with its verification state) and chat arrived through the Konto-Gruppe.
    let k = a2.kontakte().await.unwrap();
    assert_eq!(k.len(), 1);
    assert_eq!(
        (k[0].name.as_str(), k[0].zustand, k[0].gruppe.as_str()),
        ("bert", Kontaktzustand::Verifiziert, chat.as_str())
    );
    // Bert sees the new device only as a further leaf of Anna's account (no key change).
    b.synchronisieren().await.unwrap();
    assert_eq!(
        b.kontakte().await.unwrap()[0].zustand,
        Kontaktzustand::Verifiziert
    );

    b.senden(chat.clone(), "an beide".into(), false)
        .await
        .unwrap();
    a2.synchronisieren().await.unwrap();
    a.synchronisieren().await.unwrap();
    for g in [&a, &a2] {
        let m = g.nachrichten(chat.clone()).await.unwrap();
        assert!(m.iter().any(|n| n.text == "an beide" && !n.eigen));
    }
    // A message from the second device shows as own on the first.
    a2.senden(chat.clone(), "vom Zweitgerät".into(), false)
        .await
        .unwrap();
    a.synchronisieren().await.unwrap();
    b.synchronisieren().await.unwrap();
    let m = a.nachrichten(chat.clone()).await.unwrap();
    assert!(m.iter().any(|n| n.text == "vom Zweitgerät" && n.eigen));
    let m = b.nachrichten(chat.clone()).await.unwrap();
    assert!(m.iter().any(|n| n.text == "vom Zweitgerät" && !n.eigen));

    // Device names are synced.
    let ich2 = a2
        .geraete()
        .await
        .unwrap()
        .into_iter()
        .find(|g| g.dieses)
        .unwrap();
    a2.geraet_umbenennen(ich2.geraet.clone(), "Tablet".into())
        .await
        .unwrap();
    a.synchronisieren().await.unwrap();
    let liste = a.geraete().await.unwrap();
    assert_eq!(
        liste.iter().find(|g| g.geraet == ich2.geraet).unwrap().name,
        "Tablet"
    );

    // Contact deleted on one device → gone on the other.
    a.kontakt_loeschen(chat.clone()).await.unwrap();
    a2.synchronisieren().await.unwrap();
    assert!(a2.kontakte().await.unwrap().is_empty());

    // Removing the second device takes it out of every chat (Remove commit).
    let c = s.konto("cara").await;
    let qr = a.eigener_kontakt_qr().await.unwrap();
    let chat2 = c.k.kontakt_qr_scannen(qr, false).await.unwrap().gruppe;
    a.eingang_abholen().await.unwrap();
    a.synchronisieren().await.unwrap();
    a2.synchronisieren().await.unwrap();
    assert_eq!(a2.kontakte().await.unwrap().len(), 1);
    a.geraet_entfernen(ich2.id).await.unwrap();
    c.k.senden(chat2.clone(), "nach Entfernen".into(), false)
        .await
        .unwrap();
    let _ = a2.synchronisieren().await;
    assert!(
        !a2.nachrichten(chat2.clone())
            .await
            .unwrap()
            .iter()
            .any(|n| n.text == "nach Entfernen")
    );
    a.synchronisieren().await.unwrap();
    assert!(
        a.nachrichten(chat2)
            .await
            .unwrap()
            .iter()
            .any(|n| n.text == "nach Entfernen")
    );
}
