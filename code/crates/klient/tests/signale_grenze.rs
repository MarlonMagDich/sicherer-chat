//! BA-33 repair 6: typing timer and opt-out as the observer sees them, group read state with a
//! late settings announcement, and the relay boundary (nothing readable leaves the client).
mod gemeinsam;

use std::time::Duration;

use gemeinsam::{Geraet, Testserver};
use klient::api::aus_b64;
use klient::nachrichten::Sendestatus;
use klient::relais::Stoerung;

async fn kontakt(a: &Geraet, b: &Geraet) -> String {
    let qr = a.k.eigener_kontakt_qr().await.unwrap();
    let k = b.k.kontakt_qr_scannen(qr, false).await.unwrap();
    a.k.eingang_abholen().await.unwrap();
    // Exchange the settings announcements.
    for g in [a, b, a] {
        g.k.abholen(k.gruppe.clone()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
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
    for _ in 0..200 {
        if f().await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

async fn lesen(leser: &Geraet, chat: &str) {
    leser.k.abholen(chat.to_owned()).await.unwrap();
    leser.k.ansehen(chat.to_owned()).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn tippen_auffrischen_und_verzoegerter_stopp() {
    let s = Testserver::starten().await;
    let (anna, ereignisse, _) = s.konto_beobachtet("anna").await;
    let (bert, _, netz) = s.konto_beobachtet("bert").await;
    let chat = kontakt(&anna, &bert).await;
    let tippt = || !anna.k.tippt_gerade(chat.clone()).is_empty();
    let meldungen = || ereignisse.tippen.lock().unwrap().len();
    let signale = || {
        let g = netz.gesendet.lock().unwrap();
        g.iter().filter(|r| r.contains(r#""typ":"tippt""#)).count()
    };

    // One input edit: the timer repeats the start, the observer hears of it.
    bert.k.tippen(chat.clone(), true).await.unwrap();
    assert_eq!(signale(), 1);
    assert!(bis(|| async { tippt() && meldungen() == 1 }).await);
    assert!(
        bis(|| async { signale() == 2 && meldungen() == 2 }).await,
        "refreshed without another edit"
    );
    assert!(tippt());

    // From here Anna's clock lags, so nothing expires: only the stop can end the indicator.
    anna.k.uhr_vorstellen(-60_000);
    // A stop right after a signal is held back, not lost, and sent once.
    bert.k.tippen(chat.clone(), false).await.unwrap();
    assert!(bis(|| async { !tippt() }).await, "stop arrived");
    assert_eq!(signale(), 3);
    assert!(bis(|| async { meldungen() == 3 }).await);
    tokio::time::sleep(Duration::from_millis(4_500)).await;
    assert_eq!(signale(), 3, "timer ended");
    assert!(ereignisse.tippen.lock().unwrap().iter().all(|g| *g == chat));
}

#[tokio::test(flavor = "multi_thread")]
async fn abmeldung_beendet_tippanzeige() {
    let s = Testserver::starten().await;
    let (anna, ereignisse, _) = s.konto_beobachtet("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    bert.k.tippen(chat.clone(), true).await.unwrap();
    assert!(bis(|| async { !anna.k.tippt_gerade(chat.clone()).is_empty() }).await);
    // Nothing expires on Anna's side any more: only the opt-out can end the indicator.
    anna.k.uhr_vorstellen(-60_000);
    let vorher = ereignisse.tippen.lock().unwrap().len();
    bert.k.quittungen_setzen(false).await.unwrap();
    assert!(
        bis(|| async {
            let _ = anna.k.abholen(chat.clone()).await;
            anna.k.tippt_gerade(chat.clone()).is_empty()
        })
        .await
    );
    assert!(bis(|| async { ereignisse.tippen.lock().unwrap().len() > vorher }).await);
}

/// A member whose settings announcement is late does not hold the read state back.
#[tokio::test(flavor = "multi_thread")]
async fn gruppe_wartet_nicht_auf_unbekannte_einstellung() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let cara = s.konto("cara").await;
    let ab = kontakt(&anna, &bert).await;
    let ac = kontakt(&anna, &cara).await;
    cara.k.einwerfen_stoeren(Stoerung::Offline);
    let g = anna
        .k
        .gruppe_anlegen("Runde".into(), vec![ab, ac])
        .await
        .unwrap()
        .gruppe;
    bert.k.synchronisieren().await.unwrap();
    let _ = cara.k.synchronisieren().await;
    let n = anna
        .k
        .senden(g.clone(), "An alle".into(), false)
        .await
        .unwrap();
    lesen(&bert, &g).await;
    assert!(
        bis(|| async { status(&anna, &g, &n.id).await == Some(Sendestatus::Gelesen) }).await,
        "Cara's setting is unknown and not waited for"
    );

    // Once announced (on), she counts like everyone else.
    cara.k.einwerfen_stoeren(Stoerung::Keine);
    cara.k.synchronisieren().await.unwrap();
    assert!(bis(|| async { status(&anna, &g, &n.id).await == Some(Sendestatus::Gesendet) }).await);
    lesen(&cara, &g).await;
    assert!(bis(|| async { status(&anna, &g, &n.id).await == Some(Sendestatus::Gelesen) }).await);
}

/// Millisecond timestamps of today (13 digits) in `t`.
fn zeitstempel(t: &str, jetzt: u64) -> Vec<u64> {
    t.split(|c: char| !c.is_ascii_digit())
        .filter(|z| z.len() == 13)
        .filter_map(|z| z.parse().ok())
        .filter(|z: &u64| z.abs_diff(jetzt) < 86_400_000)
        .collect()
}

/// Relay boundary: everything Bert's client hands to the network while he reads, types and
/// writes, before TLS. Content, acknowledged ids and times must be in none of it, neither in
/// the frame itself nor in the decoded payload.
#[tokio::test(flavor = "multi_thread")]
async fn nichts_lesbares_an_der_relaisgrenze() {
    const TEXT_ANNA: &str = "Geheimer Text von Anna";
    const TEXT_BERT: &str = "Geheime Antwort von Bert";
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let (bert, _, netz) = s.konto_beobachtet("bert").await;
    let chat = kontakt(&anna, &bert).await;
    let n = anna
        .k
        .senden(chat.clone(), TEXT_ANNA.into(), false)
        .await
        .unwrap();
    bert.k.abholen(chat.clone()).await.unwrap();

    netz.gesendet.lock().unwrap().clear();
    lesen(&bert, &chat).await;
    assert!(
        bis(|| async { status(&anna, &chat, &n.id).await == Some(Sendestatus::Gelesen) }).await,
        "the receipt went through the recorded transport"
    );
    bert.k.tippen(chat.clone(), true).await.unwrap();
    assert!(bis(|| async { !anna.k.tippt_gerade(chat.clone()).is_empty() }).await);
    let b = bert
        .k
        .senden(chat.clone(), TEXT_BERT.into(), false)
        .await
        .unwrap();

    let jetzt = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let rahmen = netz.gesendet.lock().unwrap().clone();
    let (mut einwuerfe, mut tippt) = (0, 0);
    for r in &rahmen {
        let v: serde_json::Value = serde_json::from_str(r).unwrap_or_default();
        let daten = v["daten"].as_str().map(|d| aus_b64(d).unwrap());
        match v["typ"].as_str() {
            Some("einwerfen") if daten.is_some() => einwuerfe += 1,
            Some("tippt") => tippt += 1,
            _ => {}
        }
        let daten = daten.unwrap_or_default();
        let klar = String::from_utf8_lossy(&daten).into_owned();
        for geheim in [TEXT_ANNA, TEXT_BERT, &n.id, &b.id, "gelesen"] {
            assert!(!r.contains(geheim), "{geheim} in frame");
            assert!(!klar.contains(geheim), "{geheim} in payload");
        }
        for id in [&n.id, &b.id] {
            let roh = aus_b64(id).unwrap();
            assert!(!daten.windows(roh.len()).any(|w| w == roh), "raw id");
        }
        assert_eq!(zeitstempel(r, jetzt), Vec::<u64>::new(), "time in frame");
        assert_eq!(
            zeitstempel(&klar, jetzt),
            Vec::<u64>::new(),
            "time in payload"
        );
    }
    assert!(einwuerfe >= 2, "receipt and message recorded: {einwuerfe}");
    assert_eq!(tippt, 1);
}
