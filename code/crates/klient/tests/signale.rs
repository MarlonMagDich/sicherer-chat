//! BA-33 (AE-23): chat signals – read receipts (coupled on both sides, global and per chat,
//! groups per member), typing indicator over the ephemeral relay, optimistic sending with send
//! states, notification-tap reload.
mod gemeinsam;

use std::time::Duration;

use gemeinsam::{Geraet, Testserver};
use klient::nachrichten::Sendestatus;

async fn kontakt(a: &Geraet, b: &Geraet) -> String {
    let qr = a.k.eigener_kontakt_qr().await.unwrap();
    let k = b.k.kontakt_qr_scannen(qr, false).await.unwrap();
    a.k.eingang_abholen().await.unwrap();
    k.gruppe
}

/// Send state of own message `id` after fetching the chat.
async fn status(g: &Geraet, chat: &str, id: &str) -> Option<Sendestatus> {
    let _ = g.k.abholen(chat.to_owned()).await;
    g.k.nachrichten(chat.to_owned())
        .await
        .unwrap()
        .into_iter()
        .find(|n| n.id == id)
        .and_then(|n| n.sendestatus)
}

/// Polls `f` until it is true (background sends and relay pushes take a moment).
async fn bis<F, Fut>(mut f: F) -> bool
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    for _ in 0..100 {
        if f().await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

/// `leser` opens the chat (fetch + `ansehen`, which reports `gelesen` in the background).
async fn lesen(leser: &Geraet, chat: &str) {
    leser.k.abholen(chat.to_owned()).await.unwrap();
    leser.k.ansehen(chat.to_owned()).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn lesebestaetigung_und_tippen_beide_an() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    assert!(anna.k.quittungen().await.unwrap(), "default on");

    let n = anna
        .k
        .senden(chat.clone(), "Hallo".into(), false)
        .await
        .unwrap();
    assert_eq!(n.sendestatus, Some(Sendestatus::Gesendet));
    lesen(&bert, &chat).await;
    assert!(
        bis(|| async { status(&anna, &chat, &n.id).await == Some(Sendestatus::Gelesen) }).await
    );
    // Received messages carry no send state.
    let b = bert.k.nachrichten(chat.clone()).await.unwrap();
    assert_eq!(b[0].sendestatus, None);

    // Typing: relayed to the online contact, gone after 6 s or with a message.
    bert.k.abholen(chat.clone()).await.unwrap();
    anna.k.abholen(chat.clone()).await.unwrap();
    bert.k.tippen(chat.clone(), true).await.unwrap();
    assert!(bis(|| async { anna.k.tippt_gerade(chat.clone()) == vec!["bert"] }).await);
    anna.k.uhr_vorstellen(7_000);
    assert!(anna.k.tippt_gerade(chat.clone()).is_empty(), "expired");
    anna.k.uhr_vorstellen(-7_000);
    tokio::time::sleep(Duration::from_millis(3_100)).await;
    bert.k.uhr_vorstellen(4_000);
    bert.k.tippen(chat.clone(), true).await.unwrap();
    assert!(bis(|| async { anna.k.tippt_gerade(chat.clone()).len() == 1 }).await);
    bert.k
        .senden(chat.clone(), "Da".into(), false)
        .await
        .unwrap();
    anna.k.abholen(chat.clone()).await.unwrap();
    assert!(
        anna.k.tippt_gerade(chat.clone()).is_empty(),
        "message ends typing"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn aus_auf_einer_seite_keine_signale() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;

    // Read once while both are on, then Bert turns everything off.
    let n1 = anna
        .k
        .senden(chat.clone(), "Eins".into(), false)
        .await
        .unwrap();
    lesen(&bert, &chat).await;
    assert!(
        bis(|| async { status(&anna, &chat, &n1.id).await == Some(Sendestatus::Gelesen) }).await
    );
    bert.k.quittungen_setzen(false).await.unwrap();
    assert!(!bert.k.quittungen().await.unwrap());
    // Anna learns it and drops Bert's read position.
    assert!(
        bis(|| async {
            let _ = anna.k.abholen(chat.clone()).await;
            anna.k
                .chat_quittungen(chat.clone())
                .await
                .unwrap()
                .partner_aus
        })
        .await
    );
    assert_eq!(
        status(&anna, &chat, &n1.id).await,
        Some(Sendestatus::Gesendet)
    );

    // Bert reads, nothing is reported; Bert sees nothing of Anna either.
    let n2 = anna
        .k
        .senden(chat.clone(), "Zwei".into(), false)
        .await
        .unwrap();
    lesen(&bert, &chat).await;
    let b2 = bert
        .k
        .senden(chat.clone(), "Antwort".into(), false)
        .await
        .unwrap();
    lesen(&anna, &chat).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(
        status(&anna, &chat, &n2.id).await,
        Some(Sendestatus::Gesendet)
    );
    assert_eq!(
        status(&bert, &chat, &b2.id).await,
        Some(Sendestatus::Gesendet)
    );
    // No typing either way.
    anna.k.abholen(chat.clone()).await.unwrap();
    bert.k.tippen(chat.clone(), true).await.unwrap();
    anna.k.tippen(chat.clone(), true).await.unwrap();
    tokio::time::sleep(Duration::from_millis(800)).await;
    let _ = bert.k.abholen(chat.clone()).await;
    assert!(anna.k.tippt_gerade(chat.clone()).is_empty());
    assert!(bert.k.tippt_gerade(chat.clone()).is_empty());

    // Per-chat override on: Bert reports his position again.
    bert.k
        .chat_quittungen_setzen(chat.clone(), Some(true))
        .await
        .unwrap();
    let q = bert.k.chat_quittungen(chat.clone()).await.unwrap();
    assert_eq!((q.an, q.eigene_wahl), (true, Some(true)));
    assert!(
        bis(|| async { status(&anna, &chat, &n2.id).await == Some(Sendestatus::Gelesen) }).await
    );
    assert!(
        !anna
            .k
            .chat_quittungen(chat.clone())
            .await
            .unwrap()
            .partner_aus
    );

    // Now Anna turns this chat off: her stored read state is dropped at once.
    anna.k
        .chat_quittungen_setzen(chat.clone(), Some(false))
        .await
        .unwrap();
    assert_eq!(
        status(&anna, &chat, &n2.id).await,
        Some(Sendestatus::Gesendet)
    );
    lesen(&bert, &chat).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(
        status(&anna, &chat, &n2.id).await,
        Some(Sendestatus::Gesendet)
    );
    // Following the global switch again.
    anna.k
        .chat_quittungen_setzen(chat.clone(), None)
        .await
        .unwrap();
    assert_eq!(
        anna.k
            .chat_quittungen(chat.clone())
            .await
            .unwrap()
            .eigene_wahl,
        None
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn gruppe_gelesen_pro_mitglied() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let cara = s.konto("cara").await;
    let ab = kontakt(&anna, &bert).await;
    let ac = kontakt(&anna, &cara).await;
    let g = anna
        .k
        .gruppe_anlegen("Runde".into(), vec![ab, ac])
        .await
        .unwrap()
        .gruppe;
    bert.k.synchronisieren().await.unwrap();
    cara.k.synchronisieren().await.unwrap();

    let n = anna
        .k
        .senden(g.clone(), "An alle".into(), false)
        .await
        .unwrap();
    lesen(&bert, &g).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(
        status(&anna, &g, &n.id).await,
        Some(Sendestatus::Gesendet),
        "Cara has not read it yet"
    );
    lesen(&cara, &g).await;
    assert!(bis(|| async { status(&anna, &g, &n.id).await == Some(Sendestatus::Gelesen) }).await);

    // Cara turns receipts off (AU-39, per member): she sends none and sees none, Anna and
    // Bert still see each other's.
    cara.k.quittungen_setzen(false).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    anna.k.abholen(g.clone()).await.unwrap();
    bert.k.abholen(g.clone()).await.unwrap();
    let n2 = anna
        .k
        .senden(g.clone(), "Noch was".into(), false)
        .await
        .unwrap();
    lesen(&bert, &g).await;
    assert!(
        bis(|| async { status(&anna, &g, &n2.id).await == Some(Sendestatus::Gelesen) }).await,
        "Bert's receipt counts for Anna, Cara (off) is not waited for"
    );
    let b = bert
        .k
        .senden(g.clone(), "Von Bert".into(), false)
        .await
        .unwrap();
    lesen(&anna, &g).await;
    assert!(bis(|| async { status(&bert, &g, &b.id).await == Some(Sendestatus::Gelesen) }).await);
    // Cara, off, sends no receipt and sees no read state of others.
    let vorher = cara.k.einwuerfe_fuer_tests();
    lesen(&cara, &g).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(
        cara.k.einwuerfe_fuer_tests(),
        vorher,
        "Cara sends no receipt"
    );
    let c = cara
        .k
        .senden(g.clone(), "Von Cara".into(), false)
        .await
        .unwrap();
    lesen(&anna, &g).await;
    lesen(&bert, &g).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(status(&cara, &g, &c.id).await, Some(Sendestatus::Gesendet));
}

#[tokio::test(flavor = "multi_thread")]
async fn optimistisch_senden_und_fehler() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;

    // Visible at once as „Sendet“, goes out in the background.
    let n = anna
        .k
        .senden_im_hintergrund(chat.clone(), "Schnell".into(), false)
        .await
        .unwrap();
    assert_eq!(n.sendestatus, Some(Sendestatus::Sendet));
    assert!(
        bis(|| async { status(&anna, &chat, &n.id).await == Some(Sendestatus::Gesendet) }).await
    );
    bert.k.abholen(chat.clone()).await.unwrap();
    assert_eq!(
        bert.k.nachrichten(chat.clone()).await.unwrap()[0].text,
        "Schnell"
    );

    // The contact deleted the chat: the queued message turns into „Fehler“, a retry too.
    bert.k.kontakt_loeschen(chat.clone()).await.unwrap();
    let n = anna
        .k
        .senden_im_hintergrund(chat.clone(), "Zu spät".into(), false)
        .await
        .unwrap();
    assert!(bis(|| async { status(&anna, &chat, &n.id).await == Some(Sendestatus::Fehler) }).await);
    anna.k
        .erneut_senden(chat.clone(), n.id.clone())
        .await
        .unwrap();
    assert!(bis(|| async { status(&anna, &chat, &n.id).await == Some(Sendestatus::Fehler) }).await);
    assert!(
        anna.k
            .erneut_senden(chat.clone(), "unbekannt".into())
            .await
            .is_err()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn chat_neu_laden_holt_ab() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    bert.k
        .senden(chat.clone(), "Neu".into(), false)
        .await
        .unwrap();
    anna.k.chat_neu_laden(chat.clone()).await.unwrap();
    let a = anna.k.nachrichten(chat.clone()).await.unwrap();
    assert_eq!(a.last().map(|n| n.text.as_str()), Some("Neu"));
    assert!(anna.k.chat_neu_laden("unbekannt".into()).await.is_err());
}

/// The reload event fires for the requested chat even without news and when the fetch fails.
#[tokio::test(flavor = "multi_thread")]
async fn chat_neu_laden_meldet_chat() {
    let s = Testserver::starten().await;
    let (anna, ereignisse, netz) = s.konto_beobachtet("anna").await;
    let bert = s.konto("bert").await;
    let cara = s.konto("cara").await;
    let chat = kontakt(&anna, &bert).await;
    kontakt(&anna, &cara).await;
    anna.k.chat_neu_laden(chat.clone()).await.unwrap();
    // Let the background work of the new contacts settle (1.5 s without an event), so that the
    // event comes from the reload. On a busy machine the other chat may still report later.
    let mut ruhig = 0;
    let mut anzahl = 0;
    for _ in 0..300 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let jetzt = ereignisse.chats.lock().unwrap().len();
        ruhig = if jetzt == anzahl { ruhig + 1 } else { 0 };
        anzahl = jetzt;
        if ruhig == 15 {
            break;
        }
    }
    assert_eq!(ruhig, 15, "background work never settled");

    ereignisse.chats.lock().unwrap().clear();
    anna.k.chat_neu_laden(chat.clone()).await.unwrap();
    assert!(ereignisse.chats.lock().unwrap().contains(&chat));

    netz.offline
        .store(true, std::sync::atomic::Ordering::SeqCst);
    ereignisse.chats.lock().unwrap().clear();
    assert!(anna.k.chat_neu_laden(chat.clone()).await.is_err());
    assert!(ereignisse.chats.lock().unwrap().contains(&chat));
}

#[tokio::test(flavor = "multi_thread")]
async fn tippen_wird_nie_gespeichert() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    anna.k.abholen(chat.clone()).await.unwrap();
    // Anna's setting announcement goes out with her first send; Bert types only once he
    // knows it (BA-33 R3).
    anna.k
        .senden(chat.clone(), "Hallo".into(), false)
        .await
        .unwrap();
    bert.k.abholen(chat.clone()).await.unwrap();
    // Deposits ever made in group mailboxes: unlike the row count this ignores rows that the
    // server deletes in the background once every device has acknowledged them (FE-17).
    let einwuerfe = || -> i64 {
        s.z.db()
            .query_row(
                "SELECT SUM(naechste_seq) FROM gruppen_postfaecher",
                [],
                |r| r.get(0),
            )
            .unwrap()
    };
    let vorher = einwuerfe();
    bert.k.tippen(chat.clone(), true).await.unwrap();
    assert!(bis(|| async { !anna.k.tippt_gerade(chat.clone()).is_empty() }).await);
    assert_eq!(einwuerfe(), vorher, "tippt never reaches the mailbox table");
    // A later regular fetch shows no trace of it.
    anna.k.abholen(chat.clone()).await.unwrap();
    assert_eq!(anna.k.nachrichten(chat.clone()).await.unwrap().len(), 1);
}
