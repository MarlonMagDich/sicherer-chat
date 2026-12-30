//! FE-13: closing the app right after sending. The outbox is finished in the background, then
//! the core locks („sofort“) and leaves no socket open.
mod gemeinsam;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use gemeinsam::{Ereignisse, Geraet, Mitschnitt, Testserver};
use klient::ausgang::{Ausgangsende, ausgang_offen};
use klient::nachrichten::Sendestatus;
use klient::sperre::Sperrzeit;

struct Fall {
    _s: Testserver,
    anna: Geraet,
    bert: Geraet,
    ereignisse: Arc<Ereignisse>,
    netz: Arc<Mitschnitt>,
    chat: String,
}

/// Bert has a chat with Anna and an idle outbox.
async fn fall(sofort: bool) -> Fall {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let (bert, ereignisse, netz) = s.konto_beobachtet("bert").await;
    let qr = anna.k.eigener_kontakt_qr().await.unwrap();
    let chat = bert.k.kontakt_qr_scannen(qr, false).await.unwrap().gruppe;
    if sofort {
        let mut e = bert.k.einstellungen().await.unwrap();
        e.sperrzeit = Sperrzeit::Sofort;
        bert.k.einstellungen_setzen(e).await.unwrap();
    }
    assert!(!bert.k.vordergrund().await);
    Fall {
        _s: s,
        anna,
        bert,
        ereignisse,
        netz,
        chat,
    }
}

impl Fall {
    async fn senden(&self, text: &str) {
        self.bert
            .k
            .senden_im_hintergrund(self.chat.clone(), text.into(), false)
            .await
            .unwrap();
    }

    /// Texts Anna gets from the server now, with Bert's app closed.
    async fn bei_anna(&self) -> Vec<String> {
        self.anna.k.synchronisieren().await.unwrap();
        let mut texte = Vec::new();
        for c in self.anna.k.chats().await.unwrap() {
            for n in self.anna.k.nachrichten(c.gruppe).await.unwrap() {
                texte.push(n.text);
            }
        }
        texte
    }

    fn vermerkt(&self) -> bool {
        ausgang_offen(self.bert.verzeichnis.path().to_string_lossy().into_owned())
    }

    async fn verbindung_anhalten(&self) {
        self.netz.kanal_anhalten.store(true, Ordering::SeqCst);
        self.bert.k.relais_trennen_fuer_tests().await;
    }

    async fn bleibt_getrennt(&self) {
        for _ in 0..25 {
            assert!(!self.bert.k.relais_verbunden_fuer_tests().await, "open");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn absenden_und_sofort_hintergrund() {
    let f = fall(false).await;
    f.senden("eins").await;
    f.senden("zwei").await;
    let ende = f.bert.k.clone().hintergrund(20).await;
    assert_eq!(ende, Ausgangsende::Fertig);
    f.bleibt_getrennt().await;
    assert!(!f.vermerkt());
    assert!(f.bert.k.ist_offen().await, "15 min lock time");
    let texte = f.bei_anna().await;
    assert!(texte.contains(&"eins".into()) && texte.contains(&"zwei".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn sofort_gesperrt_mit_langsamem_netz() {
    let f = fall(true).await;
    f.verbindung_anhalten().await;
    f.senden("langsam").await;
    let k = f.bert.k.clone();
    let lauf = tokio::spawn(async move { k.hintergrund(20).await });
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!(
        f.ereignisse.gesperrt.load(Ordering::SeqCst),
        1,
        "lock screen comes before the outbox is done"
    );
    assert!(!lauf.is_finished());
    assert!(f.vermerkt(), "known even if the process dies now");
    f.netz.kanal_anhalten.store(false, Ordering::SeqCst);
    assert_eq!(lauf.await.unwrap(), Ausgangsende::Fertig);
    assert!(!f.bert.k.ist_offen().await, "locked when done");
    f.bleibt_getrennt().await;
    assert!(!f.vermerkt());
    assert!(f.bei_anna().await.contains(&"langsam".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn sofort_gesperrt_an_der_obergrenze() {
    let f = fall(true).await;
    f.verbindung_anhalten().await;
    f.senden("bleibt").await;
    let beginn = Instant::now();
    let ende = f.bert.k.clone().hintergrund(1).await;
    assert!(beginn.elapsed() < Duration::from_secs(4), "bounded");
    assert_eq!(ende, Ausgangsende::Melden);
    assert!(!f.bert.k.ist_offen().await);
    assert!(f.vermerkt());
    // Locked: a later attempt only repeats that something waits.
    assert_eq!(f.bert.k.ausgang_nachholen(1).await, Ausgangsende::Melden);
    // So does opening and closing the app without unlocking.
    assert!(f.bert.k.vordergrund().await);
    let ende = f.bert.k.clone().hintergrund(1).await;
    assert_eq!(ende, Ausgangsende::Melden);
    // The connect that was under way must not become an open socket.
    f.netz.kanal_anhalten.store(false, Ordering::SeqCst);
    f.bleibt_getrennt().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn obergrenze_entsperrt_spaeter_nachholen() {
    let f = fall(false).await;
    f.verbindung_anhalten().await;
    f.senden("spaeter").await;
    let ende = f.bert.k.clone().hintergrund(1).await;
    assert_eq!(ende, Ausgangsende::Spaeter);
    assert!(f.vermerkt());
    f.netz.kanal_anhalten.store(false, Ordering::SeqCst);
    f.bleibt_getrennt().await;
    assert_eq!(f.bert.k.ausgang_nachholen(20).await, Ausgangsende::Fertig);
    f.bleibt_getrennt().await;
    assert!(!f.vermerkt());
    assert!(f.bei_anna().await.contains(&"spaeter".into()));
}

/// A push sends what waits as well; the note for the notification follows.
#[tokio::test(flavor = "multi_thread")]
async fn push_sendet_und_raeumt_den_vermerk() {
    let f = fall(false).await;
    f.verbindung_anhalten().await;
    f.senden("push").await;
    let ende = f.bert.k.clone().hintergrund(1).await;
    assert_eq!(ende, Ausgangsende::Spaeter);
    f.netz.kanal_anhalten.store(false, Ordering::SeqCst);
    // The reconnect delay after the failed connect applies to the fetch too.
    for _ in 0..100 {
        let _ = f.bert.k.geweckt().await;
        if !f.vermerkt() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(!f.vermerkt());
    f.bleibt_getrennt().await;
    assert!(f.bei_anna().await.contains(&"push".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn rueckkehr_waehrend_des_sendens() {
    // „sofort“: locked at once, although the outbox still hangs.
    let f = fall(true).await;
    f.verbindung_anhalten().await;
    f.senden("x").await;
    let k = f.bert.k.clone();
    let lauf = tokio::spawn(async move { k.hintergrund(20).await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    let beginn = Instant::now();
    assert!(f.bert.k.vordergrund().await, "lock is due");
    assert!(beginn.elapsed() < Duration::from_secs(1));
    assert!(!f.bert.k.ist_offen().await);
    assert_eq!(lauf.await.unwrap(), Ausgangsende::Fertig);

    // Unlocked: goes on in the foreground.
    let f = fall(false).await;
    f.verbindung_anhalten().await;
    f.senden("y").await;
    let k = f.bert.k.clone();
    let lauf = tokio::spawn(async move { k.hintergrund(20).await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!f.bert.k.vordergrund().await);
    assert_eq!(lauf.await.unwrap(), Ausgangsende::Fertig);
    f.netz.kanal_anhalten.store(false, Ordering::SeqCst);
    for _ in 0..200 {
        let n = f.bert.k.nachrichten(f.chat.clone()).await.unwrap();
        if n.iter()
            .any(|n| n.text == "y" && n.sendestatus == Some(Sendestatus::Gesendet))
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("not sent in the foreground");
}

fn bild() -> klient::dateien::NeueDatei {
    klient::dateien::NeueDatei {
        name: "bild.png".into(),
        typ: "image/png".into(),
        inhalt: vec![7; 2000],
        vorschau: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn anhang_wird_fertig_hochgeladen() {
    let f = fall(true).await;
    f.netz.upload_anhalten.store(true, Ordering::SeqCst);
    let (k, chat) = (f.bert.k.clone(), f.chat.clone());
    let upload =
        tokio::spawn(async move { k.datei_senden(chat, bild(), "Bild".into(), false).await });
    tokio::time::sleep(Duration::from_millis(200)).await;
    let k = f.bert.k.clone();
    let lauf = tokio::spawn(async move { k.hintergrund(20).await });
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!lauf.is_finished(), "waits for the upload");
    f.netz.upload_anhalten.store(false, Ordering::SeqCst);
    assert_eq!(lauf.await.unwrap(), Ausgangsende::Fertig);
    let _ = upload.await.unwrap();
    assert!(!f.bert.k.ist_offen().await);
    f.bleibt_getrennt().await;
    assert!(f.bei_anna().await.contains(&"Bild".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn haengender_anhang_haelt_die_sperre_nicht_auf() {
    let f = fall(true).await;
    f.netz.upload_anhalten.store(true, Ordering::SeqCst);
    let (k, chat) = (f.bert.k.clone(), f.chat.clone());
    let upload =
        tokio::spawn(async move { k.datei_senden(chat, bild(), "Bild".into(), false).await });
    tokio::time::sleep(Duration::from_millis(200)).await;
    let beginn = Instant::now();
    let ende = f.bert.k.clone().hintergrund(1).await;
    assert!(beginn.elapsed() < Duration::from_secs(4), "bounded");
    assert_eq!(ende, Ausgangsende::Melden);
    assert!(!f.bert.k.ist_offen().await);
    assert!(upload.await.unwrap().is_err());
    f.bleibt_getrennt().await;
}

/// Nothing queued: closing the app stays quick and locks as before.
#[tokio::test(flavor = "multi_thread")]
async fn leerer_ausgang_sperrt_gleich() {
    let f = fall(true).await;
    assert_eq!(f.bert.k.clone().hintergrund(20).await, Ausgangsende::Fertig);
    let beginn = Instant::now();
    assert!(f.bert.k.vordergrund().await);
    assert!(beginn.elapsed() < Duration::from_secs(1));
    assert_eq!(f.bert.k.ausgang_nachholen(1).await, Ausgangsende::Fertig);
}
