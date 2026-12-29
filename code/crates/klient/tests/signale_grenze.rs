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
    assert!(bis(|| async { signale() == 1 }).await);
    assert!(bis(|| async { tippt() }).await);
    // From here Anna's clock lags, so nothing expires: on a loaded host a late refresh would
    // otherwise come after the expiry, which is one more event (FE-07).
    anna.k.uhr_vorstellen(-60_000);
    assert_eq!(meldungen(), 1);
    assert!(
        bis(|| async { signale() >= 2 && meldungen() >= 2 }).await,
        "refreshed without another edit"
    );
    assert!(tippt());

    // The refresh must not expire either: only the stop can end the indicator.
    anna.k.uhr_vorstellen(-60_000);
    // A stop right after a signal is held back, not lost, and sent once.
    let vorher = signale();
    bert.k.tippen(chat.clone(), false).await.unwrap();
    assert!(bis(|| async { !tippt() }).await, "stop arrived");
    assert_eq!(signale(), vorher + 1);
    assert!(bis(|| async { meldungen() == vorher + 1 }).await);
    tokio::time::sleep(Duration::from_millis(4_500)).await;
    assert_eq!(signale(), vorher + 1, "timer ended");
    assert!(ereignisse.tippen.lock().unwrap().iter().all(|g| *g == chat));
}

/// How long the client waits for a held reply (`relais::ZEITLIMIT`).
const HALTEZEIT: Duration = Duration::from_secs(30);

/// The relay forwards the signals but its replies stall: refresh and stop keep their times.
#[tokio::test(flavor = "multi_thread")]
async fn tippen_ohne_antwort_des_relais() {
    let s = Testserver::starten().await;
    let (anna, ereignisse, _) = s.konto_beobachtet("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    let meldungen = || ereignisse.tippen.lock().unwrap().len();
    let tippt = || !anna.k.tippt_gerade(chat.clone()).is_empty();
    bert.k.einwerfen_stoeren(Stoerung::TipptAntwortHaengt);
    let start = std::time::Instant::now();
    bert.k.tippen(chat.clone(), true).await.unwrap();
    assert!(bis(|| async { tippt() }).await);
    // From here Anna's clock lags, so nothing expires: the next event can only be a received
    // refresh, and only the stop can end the indicator.
    anna.k.uhr_vorstellen(-60_000);
    assert_eq!(meldungen(), 1);
    assert!(bis(|| async { meldungen() == 2 }).await, "refresh received");
    assert!(tippt());
    // The refresh must not expire either.
    anna.k.uhr_vorstellen(-60_000);
    bert.k.tippen(chat.clone(), false).await.unwrap();
    assert!(bis(|| async { !tippt() }).await, "stop arrived");
    // The first reply is held until the relay timeout: all of this happened before it.
    assert!(start.elapsed() < HALTEZEIT, "{:?}", start.elapsed());
    bert.k.einwerfen_stoeren(Stoerung::Keine);
}

/// The first start waits for the account lock longer than the throttle gap; a stop follows
/// meanwhile. The relay must not get both back to back (it would drop the stop).
#[tokio::test(flavor = "multi_thread")]
async fn stopp_waehrend_start_auf_kontosperre_wartet() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    let tippt = || !anna.k.tippt_gerade(chat.clone()).is_empty();
    let tippen = |an: bool| {
        let (k, c) = (bert.k.clone(), chat.clone());
        tokio::spawn(async move { k.tippen(c, an).await })
    };
    let sperre = bert.k.offen_fuer_tests().await;
    let start = tippen(true);
    tokio::time::sleep(Duration::from_millis(3_500)).await;
    let stopp = tippen(false);
    tokio::time::sleep(Duration::from_millis(300)).await;
    drop(sperre);
    start.await.unwrap().unwrap();
    stopp.await.unwrap().unwrap();
    // If a start got through, it must not expire: a lost stop would leave the indicator on.
    for _ in 0..50 {
        if tippt() {
            anna.k.uhr_vorstellen(-60_000);
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(bis(|| async { !tippt() }).await, "stop lost");
    // The chat still signals normally.
    bert.k.tippen(chat.clone(), true).await.unwrap();
    assert!(bis(|| async { tippt() }).await);
}

/// A typing start with the relay socket closed reconnects and arrives.
#[tokio::test(flavor = "multi_thread")]
async fn tippen_verbindet_neu() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    bert.k.relais_trennen_fuer_tests().await;
    assert!(!bert.k.relais_verbunden_fuer_tests().await);
    bert.k.tippen(chat.clone(), true).await.unwrap();
    assert!(bis(|| async { !anna.k.tippt_gerade(chat.clone()).is_empty() }).await);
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

/// Turns the stored chat into one written before read receipts existed.
async fn altbestand(g: &Geraet, chat: &str) {
    let o = g.k.offen_fuer_tests().await;
    let mut n = 0;
    for name in o.tresor.namen("").unwrap() {
        let Ok(Some(mut c)) = o.tresor.lesen_json::<serde_json::Value>(&name) else {
            continue;
        };
        if c["gruppe"] != chat || c.get("quittungen_bekannt").is_none() {
            continue;
        }
        let m = c.as_object_mut().unwrap();
        for feld in ["quittungen_bekannt", "quittungen_aus_von", "gelesen_durch"] {
            m.remove(feld);
        }
        for nachricht in m["nachrichten"].as_array_mut().unwrap() {
            let nachricht = nachricht.as_object_mut().unwrap();
            for feld in ["folge", "gemeldet"] {
                nachricht.remove(feld);
            }
        }
        o.tresor.schreiben_json(&name, &c).unwrap();
        n += 1;
    }
    assert_eq!(n, 1, "one stored chat");
}

/// Repair 7: a message stored before the upgrade is acknowledged once it is viewed; another
/// one that nobody viewed stays unacknowledged.
#[tokio::test(flavor = "multi_thread")]
async fn altbestand_angesehene_nachricht_wird_gemeldet() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    let mut ids = Vec::new();
    for text in ["Angesehen", "Nicht angesehen"] {
        let n = anna
            .k
            .senden(chat.clone(), text.into(), false)
            .await
            .unwrap();
        assert!(
            bis(|| async { status(&anna, &chat, &n.id).await == Some(Sendestatus::Gesendet) })
                .await
        );
        bert.k.abholen(chat.clone()).await.unwrap();
        altbestand(&bert, &chat).await;
        if ids.is_empty() {
            bert.k.ansehen(chat.clone()).await.unwrap();
            assert!(
                bis(|| async { status(&anna, &chat, &n.id).await == Some(Sendestatus::Gelesen) })
                    .await,
                "the viewed legacy message is acknowledged"
            );
        }
        ids.push(n.id);
    }
    // Switching off and on reports every viewed message again, but not the unviewed one. Each
    // change is awaited at Anna's side: the opt-out clears the receipt, the re-enable restores it.
    bert.k.quittungen_setzen(false).await.unwrap();
    assert!(
        bis(|| async { status(&anna, &chat, &ids[0]).await == Some(Sendestatus::Gesendet) }).await,
        "the opt-out clears the receipt"
    );
    bert.k.quittungen_setzen(true).await.unwrap();
    assert!(
        bis(|| async { status(&anna, &chat, &ids[0]).await == Some(Sendestatus::Gelesen) }).await,
        "the re-enable restores the receipt"
    );
    // One `gelesen` names all reported ids, so a wrong one would have arrived with the first.
    assert_eq!(
        status(&anna, &chat, &ids[1]).await,
        Some(Sendestatus::Gesendet)
    );
}

/// A member whose settings announcement is late does not hold the read state back.
#[tokio::test(flavor = "multi_thread")]
async fn gruppe_wartet_nicht_auf_unbekannte_einstellung() {
    spaete_einstellung(false).await;
}

/// The same in a group restored from storage without any receipt fields.
#[tokio::test(flavor = "multi_thread")]
async fn altbestand_gruppe_wartet_nicht_auf_unbekannte_einstellung() {
    spaete_einstellung(true).await;
}

async fn spaete_einstellung(alt: bool) {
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
    if alt {
        altbestand(&anna, &g).await;
    }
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

/// Whether `d` carries a time from `von..=bis` (ms): decimal digits (JSON, as in the
/// encrypted control messages) or binary integers/floats of either byte order, each in
/// milliseconds or seconds.
fn zeit_enthalten(d: &[u8], von: u64, bis: u64) -> bool {
    let passt = |z: u64| (von..=bis).contains(&z) || (von / 1000..=bis / 1000).contains(&z);
    let dezimal = d
        .split(|b| !b.is_ascii_digit())
        .filter_map(|z| std::str::from_utf8(z).ok()?.parse().ok())
        .any(passt);
    let vier = d.windows(4).any(|w| {
        let w: [u8; 4] = w.try_into().unwrap();
        passt(u32::from_be_bytes(w).into()) || passt(u32::from_le_bytes(w).into())
    });
    let acht = d.windows(8).any(|w| {
        let w: [u8; 8] = w.try_into().unwrap();
        passt(u64::from_be_bytes(w))
            || passt(u64::from_le_bytes(w))
            || passt(f64::from_be_bytes(w) as u64)
            || passt(f64::from_le_bytes(w) as u64)
    });
    dezimal || vier || acht
}

#[test]
fn zeitsuche_erkennt_alle_formen() {
    let (ms, s) = (1_790_000_123_456u64, 1_790_000_123u64);
    let formen: [Vec<u8>; 8] = [
        format!("{{\"zeit\":{ms}}}").into_bytes(),
        format!("{{\"zeit\":{s}}}").into_bytes(),
        ms.to_be_bytes().to_vec(),
        ms.to_le_bytes().to_vec(),
        s.to_be_bytes().to_vec(),
        (s as u32).to_le_bytes().to_vec(),
        (ms as f64).to_be_bytes().to_vec(),
        (s as f64).to_le_bytes().to_vec(),
    ];
    for f in formen {
        let d = [b"\xffab".as_slice(), &f, b"\xff"].concat();
        assert!(zeit_enthalten(&d, ms - 5, ms + 5), "{f:?}");
        assert!(!zeit_enthalten(&d, ms + 60_000, ms + 70_000), "{f:?}");
    }
}

/// The only fields a relay frame may carry in clear.
fn erlaubte_felder(typ: &str) -> &'static [&'static str] {
    match typ {
        "einwerfen" => &[
            "id", "typ", "ziel", "postfach", "token", "daten", "epoche", "commit", "erwartet",
            // FE-09, D-43: „no new message, no push“ – only ever `true`, checked below.
            "still",
        ],
        "tippt" => &["id", "typ", "ziel", "postfach", "token", "daten"],
        "abholen" => &["id", "typ", "ziel", "postfach", "token", "leser", "ab"],
        "quittieren" => &["id", "typ", "ziel", "postfach", "token", "leser", "bis"],
        _ => panic!("unknown frame type {typ}"),
    }
}

fn wanduhr() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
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

    // Bert's clock runs ahead, so his receipt time is known and no other time can match it.
    const VOR: u64 = 5_000_000;
    bert.k.uhr_vorstellen(VOR as i64);
    netz.gesendet.lock().unwrap().clear();
    let von = wanduhr() + VOR;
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

    let bis_zeit = wanduhr() + VOR;
    let rahmen = netz.gesendet.lock().unwrap().clone();
    let (mut einwuerfe, mut tippt, mut laut) = (0, 0, 0);
    for r in &rahmen {
        let v: serde_json::Value =
            serde_json::from_str(r).unwrap_or_else(|_| panic!("not a relay frame: {r}"));
        let typ = v["typ"].as_str().expect("frame without a type");
        for feld in v.as_object().unwrap().keys() {
            assert!(
                erlaubte_felder(typ).contains(&feld.as_str()),
                "{typ}.{feld} in clear"
            );
        }
        // The mark says nothing beyond „no message“: no kind, no other value.
        assert!(matches!(
            v.get("still"),
            None | Some(serde_json::Value::Bool(true))
        ));
        if typ == "einwerfen" && v.get("still").is_none() && v["commit"] != true {
            laut += 1;
        }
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
        assert!(
            !zeit_enthalten(r.as_bytes(), von, bis_zeit),
            "time in frame"
        );
        assert!(!zeit_enthalten(&daten, von, bis_zeit), "time in payload");
    }
    assert!(einwuerfe >= 2, "receipt and message recorded: {einwuerfe}");
    assert_eq!(tippt, 1);
    assert_eq!(laut, 1, "only the message itself may push");
}
