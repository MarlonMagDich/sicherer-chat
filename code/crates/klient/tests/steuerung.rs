//! BA-29 (AE-20): encrypted control messages – delete for everyone.
mod gemeinsam;

use gemeinsam::{Geraet, Testserver};
use klient::nachrichten::gruppenzeilen::Systemart;

async fn kontakt(a: &Geraet, b: &Geraet) -> String {
    let qr = a.k.eigener_kontakt_qr().await.unwrap();
    let k = b.k.kontakt_qr_scannen(qr, false).await.unwrap();
    a.k.eingang_abholen().await.unwrap();
    k.gruppe
}

async fn texte(g: &Geraet, chat: &str) -> Vec<String> {
    g.k.nachrichten(chat.to_owned())
        .await
        .unwrap()
        .into_iter()
        .filter(|n| n.systemart != Some(Systemart::Gruppe))
        .map(|n| n.text)
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn fuer_alle_loeschen_einzelchat_und_eigene_geraete() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    let anna2 = s.koppeln(&anna.k).await;
    let bert2 = s.koppeln(&bert.k).await;
    for g in [&anna, &anna2, &bert, &bert2] {
        g.k.synchronisieren().await.unwrap();
    }

    let weg = anna
        .k
        .senden(chat.clone(), "Versehentlich".into(), false)
        .await
        .unwrap();
    anna.k
        .senden(chat.clone(), "Bleibt".into(), false)
        .await
        .unwrap();
    bert.k
        .senden(chat.clone(), "Antwort".into(), false)
        .await
        .unwrap();
    for g in [&anna, &anna2, &bert, &bert2] {
        g.k.synchronisieren().await.unwrap();
        assert_eq!(texte(g, &chat).await.len(), 3);
    }

    // Only own messages: Bert cannot delete Anna's message.
    let f = bert
        .k
        .fuer_alle_loeschen(chat.clone(), weg.id.clone())
        .await
        .unwrap_err();
    assert_eq!(
        f.text(),
        "Nur eigene Nachrichten können für alle gelöscht werden."
    );

    anna.k
        .fuer_alle_loeschen(chat.clone(), weg.id.clone())
        .await
        .unwrap();
    assert_eq!(texte(&anna, &chat).await, vec!["Bleibt", "Antwort"]);
    for g in [&anna2, &bert, &bert2] {
        g.k.synchronisieren().await.unwrap();
        assert_eq!(texte(g, &chat).await, vec!["Bleibt", "Antwort"]);
    }
    // Already gone: a clear error.
    assert!(
        anna.k
            .fuer_alle_loeschen(chat.clone(), weg.id.clone())
            .await
            .is_err()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn fuer_alle_loeschen_gruppe() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let cara = s.konto("cara").await;
    let ab = kontakt(&anna, &bert).await;
    let ac = kontakt(&anna, &cara).await;
    let g = anna
        .k
        .gruppe_anlegen("G".into(), vec![ab, ac])
        .await
        .unwrap()
        .gruppe;
    bert.k.synchronisieren().await.unwrap();
    cara.k.synchronisieren().await.unwrap();

    let n = bert
        .k
        .senden(g.clone(), "Von Bert".into(), false)
        .await
        .unwrap();
    anna.k
        .senden(g.clone(), "Von Anna".into(), false)
        .await
        .unwrap();
    for x in [&anna, &bert, &cara] {
        x.k.synchronisieren().await.unwrap();
    }
    assert_eq!(texte(&cara, &g).await.len(), 2);

    bert.k.fuer_alle_loeschen(g.clone(), n.id).await.unwrap();
    for x in [&anna, &bert, &cara] {
        x.k.synchronisieren().await.unwrap();
        assert_eq!(texte(x, &g).await, vec!["Von Anna"]);
    }
}

async fn ohne_schutz(g: &Geraet, chat: &str) -> Vec<String> {
    g.k.chats()
        .await
        .unwrap()
        .into_iter()
        .find(|z| z.gruppe == chat)
        .unwrap()
        .ohne_bildschirmschutz
}

#[tokio::test(flavor = "multi_thread")]
async fn bildschirmfoto_und_schutzstatus() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let ab = kontakt(&anna, &bert).await;
    let bert2 = s.koppeln(&bert.k).await;
    bert2.k.synchronisieren().await.unwrap();

    // Screenshot notice: system line on both sides and on the own other device.
    anna.k
        .bildschirmfoto_melden(vec![ab.clone()], "Chat mit bert".into())
        .await
        .unwrap();
    let m = anna.k.nachrichten(ab.clone()).await.unwrap();
    assert!(m[0].system && m[0].eigen);
    assert_eq!(m[0].text, "Du hast einen Screenshot gemacht: Chat mit bert");
    for g in [&bert, &bert2] {
        g.k.synchronisieren().await.unwrap();
        let m = g.k.nachrichten(ab.clone()).await.unwrap();
        assert_eq!(m.len(), 1);
        assert!(m[0].system && !m[0].eigen);
        assert_eq!(
            m[0].text,
            "anna hat einen Screenshot gemacht: Chat mit bert"
        );
    }
    assert!(
        anna.k
            .bildschirmfoto_melden(vec![ab.clone()], " \n ".into())
            .await
            .is_err()
    );

    // Protection state: warning on the peer side only, cleared when switched back on.
    assert!(ohne_schutz(&bert, &ab).await.is_empty());
    anna.k.schutzstatus_setzen(false).await.unwrap();
    bert.k.synchronisieren().await.unwrap();
    assert_eq!(ohne_schutz(&bert, &ab).await, vec!["anna"]);
    assert!(ohne_schutz(&anna, &ab).await.is_empty());

    // A new contact gets the state with the next sync (pairing).
    let cara = s.konto("cara").await;
    let ac = kontakt(&anna, &cara).await;
    anna.k.synchronisieren().await.unwrap();
    cara.k.synchronisieren().await.unwrap();
    assert_eq!(ohne_schutz(&cara, &ac).await, vec!["anna"]);

    anna.k.schutzstatus_setzen(true).await.unwrap();
    bert.k.synchronisieren().await.unwrap();
    cara.k.synchronisieren().await.unwrap();
    assert!(ohne_schutz(&bert, &ab).await.is_empty());
    assert!(ohne_schutz(&cara, &ac).await.is_empty());
}
