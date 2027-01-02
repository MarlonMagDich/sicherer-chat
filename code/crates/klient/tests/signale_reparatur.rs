//! BA-33 repair round 1: read receipts report only viewed messages, the on/off flag syncs on
//! its own, queued positions die with an opt-out, late messages with skewed clocks stay
//! unread, typing never breaks durable delivery, and a stalled relay blocks nothing.
mod gemeinsam;

use std::time::Duration;

use gemeinsam::{Geraet, Testserver};
use klient::nachrichten::Sendestatus;
use klient::relais::Stoerung;

async fn kontakt(a: &Geraet, b: &Geraet) -> String {
    let qr = a.k.eigener_kontakt_qr().await.unwrap();
    let k = b.k.kontakt_qr_scannen(qr, false).await.unwrap();
    a.k.eingang_abholen().await.unwrap();
    k.gruppe
}

async fn status(g: &Geraet, chat: &str, id: &str) -> Option<Sendestatus> {
    let _ = g.k.abholen(chat.to_owned()).await;
    g.k.nachrichten(chat.to_owned())
        .await
        .unwrap()
        .into_iter()
        .find(|n| n.id == id)
        .and_then(|n| n.sendestatus)
}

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

async fn lesen(leser: &Geraet, chat: &str) {
    leser.k.abholen(chat.to_owned()).await.unwrap();
    leser.k.ansehen(chat.to_owned()).await.unwrap();
}

async fn partner_aus(g: &Geraet, chat: &str) -> bool {
    let _ = g.k.abholen(chat.to_owned()).await;
    g.k.chat_quittungen(chat.to_owned())
        .await
        .unwrap()
        .partner_aus
}

/// Queued `gelesen` that carry read positions.
async fn positionen(g: &Geraet, chat: &str) -> usize {
    g.k.steuer_ausgang_fuer_tests(chat.to_owned())
        .await
        .unwrap()
        .iter()
        .filter(|i| i["art"] == "gelesen" && i.get("bis").is_some())
        .count()
}

/// Finding 1: turning receipts on (own switch or the contact's) never reports unread messages.
#[tokio::test(flavor = "multi_thread")]
async fn einschalten_meldet_nur_angesehene() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;

    bert.k.quittungen_setzen(false).await.unwrap();
    assert!(bis(|| partner_aus(&anna, &chat)).await);
    let n = anna
        .k
        .senden(chat.clone(), "Ungelesen".into(), false)
        .await
        .unwrap();
    // Bert fetches (chat closed, nothing viewed) and turns receipts back on.
    bert.k.abholen(chat.clone()).await.unwrap();
    bert.k.quittungen_setzen(true).await.unwrap();
    assert!(bis(|| async { !partner_aus(&anna, &chat).await }).await);
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(
        status(&anna, &chat, &n.id).await,
        Some(Sendestatus::Gesendet)
    );

    // The contact re-enables: Bert's answer carries no unread position either.
    anna.k
        .chat_quittungen_setzen(chat.clone(), Some(false))
        .await
        .unwrap();
    assert!(bis(|| partner_aus(&bert, &chat)).await);
    let n2 = anna
        .k
        .senden(chat.clone(), "Auch ungelesen".into(), false)
        .await
        .unwrap();
    anna.k
        .chat_quittungen_setzen(chat.clone(), None)
        .await
        .unwrap();
    assert!(bis(|| async { !partner_aus(&bert, &chat).await }).await);
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(
        status(&anna, &chat, &n.id).await,
        Some(Sendestatus::Gesendet)
    );
    assert_eq!(
        status(&anna, &chat, &n2.id).await,
        Some(Sendestatus::Gesendet)
    );

    // Viewing reports it.
    lesen(&bert, &chat).await;
    assert!(
        bis(|| async { status(&anna, &chat, &n2.id).await == Some(Sendestatus::Gelesen) }).await
    );
}

/// Finding 2: both sides off and on again, and one side off → on before the other fetched.
#[tokio::test(flavor = "multi_thread")]
async fn an_aus_wird_unabhaengig_abgeglichen() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;

    anna.k.quittungen_setzen(false).await.unwrap();
    bert.k.quittungen_setzen(false).await.unwrap();
    assert!(bis(|| partner_aus(&anna, &chat)).await);
    assert!(bis(|| partner_aus(&bert, &chat)).await);
    anna.k.quittungen_setzen(true).await.unwrap();
    bert.k.quittungen_setzen(true).await.unwrap();
    assert!(bis(|| async { !partner_aus(&anna, &chat).await }).await);
    assert!(bis(|| async { !partner_aus(&bert, &chat).await }).await);
    let n = anna
        .k
        .senden(chat.clone(), "Wieder an".into(), false)
        .await
        .unwrap();
    lesen(&bert, &chat).await;
    assert!(
        bis(|| async { status(&anna, &chat, &n.id).await == Some(Sendestatus::Gelesen) }).await
    );

    // Off and on again before Bert fetched anything in between (no message from Bert yet in
    // this direction): Bert must not keep Anna marked off.
    let anna2 = s.konto("anna2").await;
    let chat2 = kontakt(&anna2, &bert).await;
    anna2.k.quittungen_setzen(false).await.unwrap();
    anna2.k.quittungen_setzen(true).await.unwrap();
    // Both signals go out through the background outbox (BA-33 R4): wait for the result.
    assert!(bis(|| async { !partner_aus(&bert, &chat2).await }).await);
    let n2 = bert
        .k
        .senden(chat2.clone(), "Hallo".into(), false)
        .await
        .unwrap();
    lesen(&anna2, &chat2).await;
    assert!(
        bis(|| async { status(&bert, &chat2, &n2.id).await == Some(Sendestatus::Gelesen) }).await
    );
}

/// Finding 3: a position queued offline does not leave after the contact's opt-out arrived.
#[tokio::test(flavor = "multi_thread")]
async fn warteschlange_verwirft_nach_abmeldung() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    anna.k
        .senden(chat.clone(), "Hallo".into(), false)
        .await
        .unwrap();

    bert.k.einwerfen_stoeren(Stoerung::Offline);
    lesen(&bert, &chat).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(positionen(&bert, &chat).await, 1, "queued while offline");

    anna.k
        .chat_quittungen_setzen(chat.clone(), Some(false))
        .await
        .unwrap();
    assert!(bis(|| partner_aus(&bert, &chat)).await);
    assert_eq!(
        positionen(&bert, &chat).await,
        0,
        "dropped with the opt-out"
    );

    // Back online: nothing positional goes out, the queue drains.
    bert.k.einwerfen_stoeren(Stoerung::Keine);
    bert.k
        .senden(chat.clone(), "Wieder da".into(), false)
        .await
        .unwrap();
    assert!(
        bis(|| async {
            bert.k
                .steuer_ausgang_fuer_tests(chat.clone())
                .await
                .unwrap()
                .is_empty()
        })
        .await
    );
}

/// Finding 4: a message delivered late with an earlier (skewed) timestamp does not fall into a
/// read range reported before it arrived.
#[tokio::test(flavor = "multi_thread")]
async fn spaete_nachricht_mit_alter_zeit_bleibt_ungelesen() {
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
    cara.k.abholen(g.clone()).await.unwrap();

    cara.k
        .senden(g.clone(), "Von Cara".into(), false)
        .await
        .unwrap();
    lesen(&bert, &g).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    // Anna's clock is an hour behind: her message sorts before Cara's everywhere.
    anna.k.uhr_vorstellen(-3_600_000);
    let n = anna
        .k
        .senden(g.clone(), "Spät, alte Zeit".into(), false)
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(
        status(&anna, &g, &n.id).await,
        Some(Sendestatus::Gesendet),
        "Bert has not seen it"
    );
    lesen(&bert, &g).await;
    lesen(&cara, &g).await;
    assert!(bis(|| async { status(&anna, &g, &n.id).await == Some(Sendestatus::Gelesen) }).await);
}

/// Finding 5: typing signals while the contact is offline never push the next stored message
/// beyond the MLS forward distance (`MAX_VORAUS` = 2000 generations).
#[tokio::test(flavor = "multi_thread")]
async fn tippen_bricht_zustellung_nicht() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    anna.k.abholen(chat.clone()).await.unwrap();
    bert.k.abholen(chat.clone()).await.unwrap();

    bert.k.sperren().await;
    for _ in 0..(kern::gruppe::MAX_VORAUS + 100) {
        anna.k.uhr_vorstellen(4_001);
        anna.k.tippen(chat.clone(), true).await.unwrap();
    }
    anna.k
        .senden(chat.clone(), "Nach dem Tippen".into(), false)
        .await
        .unwrap();
    bert.k
        .clone()
        .entsperren_mit_passphrase(gemeinsam::PASSPHRASE.into())
        .await
        .unwrap();
    bert.k.abholen(chat.clone()).await.unwrap();
    let m = bert.k.nachrichten(chat.clone()).await.unwrap();
    assert!(
        m.iter().any(|n| n.text == "Nach dem Tippen"),
        "stored message decrypts after the typing burst"
    );
}

/// Finding 6: with the relay stalled, enqueueing and reading stay immediate; the queue drains
/// by itself once the relay answers again.
#[tokio::test(flavor = "multi_thread")]
async fn haengendes_relais_blockiert_nichts() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    anna.k.abholen(chat.clone()).await.unwrap();

    anna.k.einwerfen_stoeren(Stoerung::Haengt);
    let schnell = Duration::from_secs(3);
    let eins = tokio::time::timeout(
        schnell,
        anna.k
            .senden_im_hintergrund(chat.clone(), "Eins".into(), false),
    )
    .await
    .expect("first enqueue not blocked")
    .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let zwei = tokio::time::timeout(
        schnell,
        anna.k
            .senden_im_hintergrund(chat.clone(), "Zwei".into(), false),
    )
    .await
    .expect("second enqueue not blocked by the stalled worker")
    .unwrap();
    let liste = tokio::time::timeout(schnell, anna.k.nachrichten(chat.clone()))
        .await
        .expect("reading not blocked")
        .unwrap();
    for id in [&eins.id, &zwei.id] {
        let n = liste.iter().find(|n| &n.id == id).unwrap();
        assert_eq!(n.sendestatus, Some(Sendestatus::Sendet));
    }

    // Relay answers again: both go out without a manual retry or fetch.
    anna.k.einwerfen_stoeren(Stoerung::Keine);
    let gesendet = |id: String| {
        let k = anna.k.clone();
        let chat = chat.clone();
        async move {
            k.nachrichten(chat)
                .await
                .unwrap()
                .into_iter()
                .find(|n| n.id == id)
                .and_then(|n| n.sendestatus)
                == Some(Sendestatus::Gesendet)
        }
    };
    assert!(bis(|| gesendet(eins.id.clone())).await);
    assert!(bis(|| gesendet(zwei.id.clone())).await);
    bert.k.abholen(chat.clone()).await.unwrap();
    let b = bert.k.nachrichten(chat.clone()).await.unwrap();
    assert!(b.iter().any(|n| n.text == "Eins") && b.iter().any(|n| n.text == "Zwei"));
}

/// R2 finding 1: 1:1, the sender's clock moves backward between two messages; the later one
/// sorts before the acknowledged one but stays unread.
#[tokio::test(flavor = "multi_thread")]
async fn uhr_rueckwaerts_bleibt_ungelesen() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    let n1 = anna
        .k
        .senden(chat.clone(), "Erst".into(), false)
        .await
        .unwrap();
    lesen(&bert, &chat).await;
    assert!(
        bis(|| async { status(&anna, &chat, &n1.id).await == Some(Sendestatus::Gelesen) }).await
    );
    anna.k.uhr_vorstellen(-3_600_000);
    let n2 = anna
        .k
        .senden(chat.clone(), "Dann, Uhr zurück".into(), false)
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(
        status(&anna, &chat, &n2.id).await,
        Some(Sendestatus::Gesendet)
    );
    assert_eq!(
        status(&anna, &chat, &n1.id).await,
        Some(Sendestatus::Gelesen)
    );
    lesen(&bert, &chat).await;
    assert!(
        bis(|| async { status(&anna, &chat, &n2.id).await == Some(Sendestatus::Gelesen) }).await
    );
}

/// AU-39 (replaces R2 finding 2): a group member who is off sends no signals and shows none;
/// the members who are on still see each other's receipts and typing.
#[tokio::test(flavor = "multi_thread")]
async fn gruppe_abgemeldetes_mitglied_nur_selbst_stumm() {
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
    cara.k.abholen(g.clone()).await.unwrap();

    // AU-39: Cara off silences only Cara. Bert still sends receipts and typing, Anna sees
    // them, Cara's client drops them.
    cara.k.quittungen_setzen(false).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    anna.k.abholen(g.clone()).await.unwrap();
    bert.k.abholen(g.clone()).await.unwrap();
    anna.k
        .senden(g.clone(), "An alle".into(), false)
        .await
        .unwrap();
    let vorher = bert.k.einwuerfe_fuer_tests();
    lesen(&bert, &g).await;
    assert!(
        bis(|| async { bert.k.einwuerfe_fuer_tests() > vorher }).await,
        "gelesen deposited for Anna"
    );
    tokio::time::sleep(Duration::from_millis(3_100)).await;
    cara.k.abholen(g.clone()).await.unwrap();
    anna.k.abholen(g.clone()).await.unwrap();
    bert.k.tippen(g.clone(), true).await.unwrap();
    assert!(
        bis(|| async { !anna.k.tippt_gerade(g.clone()).is_empty() }).await,
        "typing reaches Anna"
    );
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        cara.k.tippt_gerade(g.clone()).is_empty(),
        "Cara (off) shows no typing"
    );
    // Cara sends nothing while off.
    let vorher = cara.k.einwuerfe_fuer_tests();
    lesen(&cara, &g).await;
    cara.k.tippen(g.clone(), true).await.unwrap();
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(cara.k.einwuerfe_fuer_tests(), vorher);
    assert_eq!(positionen(&cara, &g).await, 0);
    assert!(bert.k.tippt_gerade(g.clone()).is_empty());
}

/// R2 finding 3: a contact added after turning receipts off globally learns it at once.
#[tokio::test(flavor = "multi_thread")]
async fn neuer_kontakt_nach_globalem_aus() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    bert.k.quittungen_setzen(false).await.unwrap();
    let chat = kontakt(&anna, &bert).await;
    assert!(
        bis(|| partner_aus(&anna, &chat)).await,
        "Anna knows before Bert sent anything"
    );
    // Anna sends neither typing nor positions to Bert.
    bert.k
        .senden(chat.clone(), "Hi".into(), false)
        .await
        .unwrap();
    assert!(
        bis(|| async { anna.k.einwuerfe_fuer_tests() == 1 }).await,
        "Anna's own setting, announced in the background, is out"
    );
    let vorher = anna.k.einwuerfe_fuer_tests();
    lesen(&anna, &chat).await;
    anna.k.tippen(chat.clone(), true).await.unwrap();
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(anna.k.einwuerfe_fuer_tests(), vorher);
    assert_eq!(positionen(&anna, &chat).await, 0);
    assert!(bert.k.tippt_gerade(chat.clone()).is_empty());
}

/// R3 finding 5: while the new contact's setting has not arrived (its notice delayed), this
/// side sends no typing and no positions; the notice still arrives afterwards.
#[tokio::test(flavor = "multi_thread")]
async fn neuer_kontakt_ansage_verzoegert() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    bert.k.quittungen_setzen(false).await.unwrap();
    bert.k.einwerfen_stoeren(Stoerung::Offline);
    let chat = kontakt(&bert, &anna).await;
    let _ = bert.k.abholen(chat.clone()).await;
    anna.k
        .senden(chat.clone(), "Hallo".into(), false)
        .await
        .unwrap();
    assert!(!partner_aus(&anna, &chat).await, "notice still held back");
    let vorher = anna.k.einwuerfe_fuer_tests();
    anna.k.tippen(chat.clone(), true).await.unwrap();
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(anna.k.einwuerfe_fuer_tests(), vorher);
    assert_eq!(positionen(&anna, &chat).await, 0);
    assert!(bert.k.tippt_gerade(chat.clone()).is_empty());

    bert.k.einwerfen_stoeren(Stoerung::Keine);
    let _ = bert.k.abholen(chat.clone()).await;
    assert!(bis(|| partner_aus(&anna, &chat)).await);
}

/// R2 finding 4: failed deposits between typing bursts do not reopen the typing allowance; the
/// locked recipient still decrypts every stored message afterwards.
#[tokio::test(flavor = "multi_thread")]
async fn fehlgeschlagene_einwuerfe_geben_tippen_nicht_frei() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    anna.k.abholen(chat.clone()).await.unwrap();
    bert.k.abholen(chat.clone()).await.unwrap();

    bert.k.sperren().await;
    let mut texte = Vec::new();
    for runde in 0..3 {
        anna.k.einwerfen_stoeren(Stoerung::Offline);
        let t = format!("Runde {runde}");
        anna.k
            .senden_im_hintergrund(chat.clone(), t.clone(), false)
            .await
            .unwrap();
        texte.push(t);
        tokio::time::sleep(Duration::from_millis(300)).await;
        for _ in 0..700 {
            anna.k.uhr_vorstellen(4_001);
            anna.k.tippen(chat.clone(), true).await.unwrap();
        }
    }
    anna.k.einwerfen_stoeren(Stoerung::Keine);
    anna.k
        .senden(chat.clone(), "Zum Schluss".into(), false)
        .await
        .unwrap();
    texte.push("Zum Schluss".into());
    bert.k
        .clone()
        .entsperren_mit_passphrase(gemeinsam::PASSPHRASE.into())
        .await
        .unwrap();
    assert!(
        bis(|| async {
            let _ = anna.k.abholen(chat.clone()).await;
            let _ = bert.k.abholen(chat.clone()).await;
            let m = bert.k.nachrichten(chat.clone()).await.unwrap();
            texte.iter().all(|t| m.iter().any(|n| &n.text == t))
        })
        .await,
        "every stored message decrypts"
    );
}

/// R2 finding 5: a reload while a background deposit waits for its reply does not deposit the
/// same item again.
#[tokio::test(flavor = "multi_thread")]
async fn neu_laden_waehrend_einwurf_sendet_nicht_doppelt() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    anna.k.abholen(chat.clone()).await.unwrap();
    // Flushes the setting announcement of the new chat (BA-33 R3), so only "Eins" is queued.
    anna.k
        .senden(chat.clone(), "Vorher".into(), false)
        .await
        .unwrap();

    anna.k.einwerfen_stoeren(Stoerung::Haengt);
    let start = anna.k.einwuerfe_fuer_tests();
    let eins = anna
        .k
        .senden_im_hintergrund(chat.clone(), "Eins".into(), false)
        .await
        .unwrap();
    // Wait until the worker's deposit is in flight (it hangs from here on).
    assert!(bis(|| async { anna.k.einwuerfe_fuer_tests() > start }).await);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let vorher = anna.k.einwuerfe_fuer_tests();
    tokio::time::timeout(Duration::from_secs(5), anna.k.chat_neu_laden(chat.clone()))
        .await
        .expect("reload does not wait for the pending deposit")
        .unwrap();
    let _ = anna.k.abholen(chat.clone()).await;
    assert_eq!(
        anna.k.einwuerfe_fuer_tests(),
        vorher,
        "item not deposited twice"
    );
    anna.k.einwerfen_stoeren(Stoerung::Keine);
    assert!(
        bis(|| async { status(&anna, &chat, &eins.id).await == Some(Sendestatus::Gesendet) }).await
    );
    // Exactly one more deposit (the retry after the stall), not one per drain path.
    assert_eq!(anna.k.einwuerfe_fuer_tests(), vorher + 1);
}

/// R3 finding 2: with two devices on the sender's account, a receipt for a message from the
/// paired device never marks an earlier-queued message of this device that the reader has not
/// received yet (receipts name explicit ids).
#[tokio::test(flavor = "multi_thread")]
async fn gekoppeltes_geraet_quittung_nur_fuer_genannte() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let anna2 = s.koppeln(&anna.k).await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    anna2.k.synchronisieren().await.unwrap();
    assert!(bis(|| async { anna2.k.abholen(chat.clone()).await.is_ok() }).await);

    // Queued first on device 1 (local order before the paired device's message), held back.
    anna.k.einwerfen_stoeren(Stoerung::Offline);
    let frueh = anna
        .k
        .senden_im_hintergrund(chat.clone(), "Vom ersten Gerät".into(), false)
        .await
        .unwrap();
    let spaet = anna2
        .k
        .senden(chat.clone(), "Vom zweiten Gerät".into(), false)
        .await
        .unwrap();
    lesen(&bert, &chat).await;
    assert!(
        bis(|| async { status(&anna, &chat, &spaet.id).await == Some(Sendestatus::Gelesen) }).await
    );
    anna.k.einwerfen_stoeren(Stoerung::Keine);
    assert!(
        bis(|| async { status(&anna, &chat, &frueh.id).await == Some(Sendestatus::Gesendet) })
            .await
    );
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        status(&anna, &chat, &frueh.id).await,
        Some(Sendestatus::Gesendet)
    );
    lesen(&bert, &chat).await;
    assert!(
        bis(|| async { status(&anna, &chat, &frueh.id).await == Some(Sendestatus::Gelesen) }).await
    );
}

/// Round 4 (BA-33 R4): every failed attempt resends the bytes prepared for the head of the
/// outbox, so an outage with more attempts than the ratchet's forward limit does not leave
/// a gap the recipient cannot skip.
#[tokio::test(flavor = "multi_thread")]
async fn lange_stoerung_verbraucht_keine_generationen() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    anna.k.abholen(chat.clone()).await.unwrap();
    bert.k.abholen(chat.clone()).await.unwrap();

    anna.k.einwerfen_stoeren(Stoerung::Offline);
    let erste = anna
        .k
        .senden(chat.clone(), "Erste".into(), false)
        .await
        .unwrap();
    assert_ne!(erste.sendestatus, Some(Sendestatus::Gesendet));
    // Each drain attempt tries the queued head and fails again.
    for _ in 0..(kern::gruppe::MAX_VORAUS + 100) {
        anna.k.ausgang_fuer_tests(chat.clone()).await;
    }
    anna.k.einwerfen_stoeren(Stoerung::Keine);
    anna.k
        .senden(chat.clone(), "Wieder da".into(), false)
        .await
        .unwrap();
    bert.k.abholen(chat.clone()).await.unwrap();
    let m = bert.k.nachrichten(chat.clone()).await.unwrap();
    assert!(
        m.iter().any(|n| n.text == "Erste"),
        "first message decrypts"
    );
    assert!(m.iter().any(|n| n.text == "Wieder da"));
}

/// Enqueueing and reading stay immediate while the background outbox waits on the network.
async fn bleibt_bedienbar(g: &Geraet, chat: &str, text: &str) -> String {
    let schnell = Duration::from_secs(3);
    let n = tokio::time::timeout(
        schnell,
        g.k.senden_im_hintergrund(chat.to_owned(), text.into(), false),
    )
    .await
    .expect("enqueue not blocked")
    .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let zwei = tokio::time::timeout(
        schnell,
        g.k.senden_im_hintergrund(chat.to_owned(), format!("{text} 2"), false),
    )
    .await
    .expect("second enqueue not blocked by the waiting worker")
    .unwrap();
    let liste = tokio::time::timeout(schnell, g.k.nachrichten(chat.to_owned()))
        .await
        .expect("reading not blocked")
        .unwrap();
    assert!(liste.iter().any(|m| m.id == n.id) && liste.iter().any(|m| m.id == zwei.id));
    n.id
}

async fn gesendet(g: &Geraet, chat: &str, id: &str) -> bool {
    g.k.nachrichten(chat.to_owned())
        .await
        .unwrap()
        .into_iter()
        .find(|n| n.id == id)
        .and_then(|n| n.sendestatus)
        == Some(Sendestatus::Gesendet)
}

/// Round 4, finding 2a: a stalled reconnect of the background outbox holds no lock.
#[tokio::test(flavor = "multi_thread")]
async fn haengender_verbindungsaufbau_blockiert_nichts() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    anna.k.abholen(chat.clone()).await.unwrap();

    anna.k.relais_trennen_fuer_tests().await;
    anna.k.einwerfen_stoeren(Stoerung::VerbindungHaengt);
    let id = bleibt_bedienbar(&anna, &chat, "Eins").await;
    anna.k.einwerfen_stoeren(Stoerung::Keine);
    assert!(bis(|| gesendet(&anna, &chat, &id)).await);
}

/// Round 4, finding 2b: a pending Welcome is awaited without the lock as well.
#[tokio::test(flavor = "multi_thread")]
async fn haengendes_welcome_blockiert_nichts() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    anna.k.abholen(chat.clone()).await.unwrap();

    anna.k
        .welcome_einreihen_fuer_tests(chat.clone(), "AAAA".into(), "AAAA".into())
        .await
        .unwrap();
    anna.k.einwerfen_stoeren(Stoerung::Haengt);
    let vorher = anna.k.einwuerfe_fuer_tests();
    bleibt_bedienbar(&anna, &chat, "Eins").await;
    assert!(anna.k.einwuerfe_fuer_tests() > vorher, "welcome in flight");
    anna.k.einwerfen_stoeren(Stoerung::Keine);
}

/// Round 4, finding 2c: the fetch after `epoche_veraltet` waits for its reply unlocked, and
/// the queue drains once the relay answers.
#[tokio::test(flavor = "multi_thread")]
async fn haengende_epochenerholung_blockiert_nichts() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    anna.k.abholen(chat.clone()).await.unwrap();
    bert.k.abholen(chat.clone()).await.unwrap();

    // Bert's update commit (policy due after 7 days) moves the chat to a new epoch that
    // Anna has not fetched.
    anna.k.relais_trennen_fuer_tests().await;
    bert.k.uhr_vorstellen(8 * 24 * 3600 * 1000);
    bert.k
        .senden(chat.clone(), "Vor dem Commit".into(), false)
        .await
        .unwrap();
    anna.k.einwerfen_stoeren(Stoerung::AbholenHaengt);
    let id = bleibt_bedienbar(&anna, &chat, "Nach dem Commit").await;
    anna.k.einwerfen_stoeren(Stoerung::Keine);
    assert!(bis(|| gesendet(&anna, &chat, &id)).await);
    bert.k.abholen(chat.clone()).await.unwrap();
    let b = bert.k.nachrichten(chat.clone()).await.unwrap();
    assert!(b.iter().any(|n| n.text == "Nach dem Commit"));
}
