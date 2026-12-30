//! BA-19: own devices – pairing snapshot, own-device Welcomes, sync items, removal.
mod gemeinsam;

use gemeinsam::Testserver;
use klient::kontakte::Kontaktzustand;

#[tokio::test(flavor = "multi_thread")]
async fn zweites_geraet_bekommt_chats_und_nachrichten() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let (a, b) = (anna.k.clone(), bert.k.clone());
    let qr = a.eigener_kontakt_qr().await.unwrap();
    let chat = b.kontakt_qr_scannen(qr, false).await.unwrap().gruppe;
    a.eingang_abholen().await.unwrap();

    let anna2 = s.koppeln(&a).await;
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
    // The removed device got the queued wipe command at login and wiped itself (BA-21 T06).
    let _ = a2.synchronisieren().await;
    assert!(
        a2.nachrichten(chat2.clone())
            .await
            .map_or(true, |m| !m.iter().any(|n| n.text == "nach Entfernen"))
    );
    a2.loeschung_abwarten().await;
    assert!(!a2.eingerichtet());
    a.synchronisieren().await.unwrap();
    assert!(
        a.nachrichten(chat2)
            .await
            .unwrap()
            .iter()
            .any(|n| n.text == "nach Entfernen")
    );
}

/// BA-30 (R-33): muting a chat reaches the own devices – in the pairing snapshot and later as
/// sync item; unmuting travels back.
#[tokio::test(flavor = "multi_thread")]
async fn stummschalten_wird_abgeglichen() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let (a, b) = (anna.k.clone(), bert.k.clone());
    let qr = a.eigener_kontakt_qr().await.unwrap();
    let chat = b.kontakt_qr_scannen(qr, false).await.unwrap().gruppe;
    a.eingang_abholen().await.unwrap();

    assert!(a.stumme_chats().await.unwrap().is_empty());
    a.chat_stumm_setzen(chat.clone(), true).await.unwrap();
    assert_eq!(a.stumme_chats().await.unwrap(), vec![chat.clone()]);
    assert!(a.chat_stumm_setzen("unbekannt".into(), true).await.is_err());

    // After a wake-up: a message in the muted chat raises no notification (BA-30 T09).
    // In the background the relay is closed: only the wake-up fetches.
    a.clone().hintergrund(20).await;
    b.senden(chat.clone(), "leise".into(), false).await.unwrap();
    assert!(!a.geweckt().await.unwrap());
    let m = a.nachrichten(chat.clone()).await.unwrap();
    assert!(m.iter().any(|n| n.text == "leise"));

    // Snapshot: the new device starts muted.
    let anna2 = s.koppeln(&a).await;
    let a2 = anna2.k.clone();
    a2.synchronisieren().await.unwrap();
    assert_eq!(a2.stumme_chats().await.unwrap(), vec![chat.clone()]);

    // Unmuted on the second device → unmuted on the first.
    a2.chat_stumm_setzen(chat.clone(), false).await.unwrap();
    a.synchronisieren().await.unwrap();
    assert!(a.stumme_chats().await.unwrap().is_empty());
    // Bert first takes in the commit that added Anna's second device.
    b.synchronisieren().await.unwrap();
    // In the background the relay is closed: only the wake-up fetches.
    a.clone().hintergrund(20).await;
    b.senden(chat.clone(), "laut".into(), false).await.unwrap();
    assert!(a.geweckt().await.unwrap());
    let m = a.nachrichten(chat.clone()).await.unwrap();
    assert!(m.iter().any(|n| n.text == "laut"));
    // Nothing new: no notification.
    assert!(!a.geweckt().await.unwrap());
    // And muted again from the first → second.
    a.chat_stumm_setzen(chat.clone(), true).await.unwrap();
    a2.synchronisieren().await.unwrap();
    assert_eq!(a2.stumme_chats().await.unwrap(), vec![chat.clone()]);
}
