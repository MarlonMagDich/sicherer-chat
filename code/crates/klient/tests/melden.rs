//! BA-22 (port of BA-14): report received messages to the operator, block and unblock.
mod gemeinsam;

use gemeinsam::Testserver;
use klient::melden::{Meldegrund, meldegruende, meldegrund_text};

fn meldungen(s: &Testserver) -> i64 {
    s.z.db()
        .query_row("SELECT COUNT(*) FROM meldungen", [], |r| r.get(0))
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn melden_und_blockieren() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let (a, b) = (anna.k.clone(), bert.k.clone());
    let qr = a.eigener_kontakt_qr().await.unwrap();
    let chat_b = b.kontakt_qr_scannen(qr, false).await.unwrap().gruppe;
    a.eingang_abholen().await.unwrap();
    let chat_a = a.kontakte().await.unwrap()[0].gruppe.clone();

    b.senden(chat_b.clone(), "Kauf jetzt!".into(), false)
        .await
        .unwrap();
    let eigene = a
        .senden(chat_a.clone(), "Nein danke".into(), false)
        .await
        .unwrap();
    a.abholen(chat_a.clone()).await.unwrap();
    let fremd: Vec<String> = a
        .nachrichten(chat_a.clone())
        .await
        .unwrap()
        .into_iter()
        .filter(|n| !n.eigen)
        .map(|n| n.id)
        .collect();
    assert_eq!(fremd.len(), 1);

    // Own messages are never part of a report; nothing chosen → German error, nothing sent.
    let f = a
        .nachrichten_melden(chat_a.clone(), vec![eigene.id], Meldegrund::Spam, "".into())
        .await
        .unwrap_err();
    assert_eq!(f.text(), "Wähle mindestens eine Nachricht aus.");
    let f = a
        .nachrichten_melden(
            chat_a.clone(),
            vec!["x".into(); 21],
            Meldegrund::Spam,
            "".into(),
        )
        .await
        .unwrap_err();
    assert_eq!(f.text(), "Du kannst höchstens 20 Nachrichten melden.");
    assert_eq!(meldungen(&s), 0);
    a.nachrichten_melden(chat_a.clone(), fremd, Meldegrund::Spam, " Werbung ".into())
        .await
        .unwrap();
    assert_eq!(meldungen(&s), 1);
    assert_eq!(meldegruende().len(), 5);
    assert_eq!(
        meldegrund_text(Meldegrund::Belaestigung),
        "Belästigung oder Beleidigung"
    );

    // Block: contact gone, on the list; a new request from bert is discarded unseen.
    a.kontakt_blockieren(chat_a.clone()).await.unwrap();
    assert!(a.kontakte().await.unwrap().is_empty());
    let liste = a.blockierte().await.unwrap();
    assert_eq!(liste.len(), 1);
    assert_eq!(liste[0].name, "bert");
    b.kontakt_loeschen(chat_b.clone()).await.unwrap();
    b.kontakt_anfragen("anna".into()).await.unwrap();
    a.eingang_abholen().await.unwrap();
    assert!(a.anfragen().await.unwrap().is_empty());

    // Unblocked: requests arrive again.
    a.blockierung_aufheben(liste[0].identitaet.clone())
        .await
        .unwrap();
    assert!(a.blockierte().await.unwrap().is_empty());
    let carl = s.konto("carl").await;
    carl.k.kontakt_anfragen("anna".into()).await.unwrap();
    a.eingang_abholen().await.unwrap();
    assert_eq!(a.anfragen().await.unwrap().len(), 1);
}
