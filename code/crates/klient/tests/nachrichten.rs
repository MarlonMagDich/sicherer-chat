//! BA-19: 1:1 messaging, delivery state, self-destruct, Update policy, one-time view.
mod gemeinsam;

use gemeinsam::{Geraet, Testserver};
use klient::nachrichten::inhalt::Zustellung;

/// Two accounts that are contacts (QR in person); returns the chat id.
pub async fn paar(s: &Testserver, a: &str, b: &str) -> (Geraet, Geraet, String) {
    let ga = s.konto(a).await;
    let gb = s.konto(b).await;
    let qr = ga.k.eigener_kontakt_qr().await.unwrap();
    let k = gb.k.kontakt_qr_scannen(qr, false).await.unwrap();
    assert_eq!(ga.k.eingang_abholen().await.unwrap().len(), 1);
    (ga, gb, k.gruppe)
}

#[tokio::test(flavor = "multi_thread")]
async fn senden_empfangen_zustellen() {
    let s = Testserver::starten().await;
    let (anna, bert, chat) = paar(&s, "anna", "bert").await;
    let (a, b) = (anna.k.clone(), bert.k.clone());

    let n = a
        .senden(chat.clone(), "Hallo Bert ".into(), false)
        .await
        .unwrap();
    assert_eq!(n.text, "Hallo Bert");
    assert_eq!(n.zustand, Some(Zustellung::Gesendet));
    assert!(a.senden(chat.clone(), "  ".into(), false).await.is_err());
    assert!(
        a.senden(chat.clone(), "x".repeat(4001), false)
            .await
            .is_err()
    );

    b.synchronisieren().await.unwrap();
    let m = b.nachrichten(chat.clone()).await.unwrap();
    assert_eq!(m.len(), 1);
    assert_eq!((m[0].text.as_str(), m[0].eigen), ("Hallo Bert", false));
    let z = b.chats().await.unwrap();
    assert_eq!((z[0].titel.as_str(), z[0].ungelesen), ("anna", 1));
    b.ansehen(chat.clone()).await.unwrap();
    assert_eq!(b.chats().await.unwrap()[0].ungelesen, 0);

    // Every device of the group acked → „zugestellt“ on the sender.
    a.abholen(chat.clone()).await.unwrap();
    let m = a.nachrichten(chat.clone()).await.unwrap();
    assert_eq!(m[0].zustand, Some(Zustellung::Zugestellt));

    b.senden(chat.clone(), "Hallo Anna".into(), false)
        .await
        .unwrap();
    a.abholen(chat.clone()).await.unwrap();
    let m = a.nachrichten(chat.clone()).await.unwrap();
    assert_eq!(m.len(), 2);
    assert_eq!(m[1].text, "Hallo Anna");
}
