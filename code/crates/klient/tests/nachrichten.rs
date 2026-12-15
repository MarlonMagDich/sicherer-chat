//! BA-19: 1:1 messaging, delivery state, self-destruct, Update policy, one-time view.
mod gemeinsam;

use gemeinsam::{Geraet, Testserver};
use klient::dateien::NeueDatei;
use klient::nachrichten::inhalt::Zustellung;
use klient::selbstloeschen::Regel;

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

/// True if any file below `pfad` contains `nadel` (plaintext check of the app directory).
pub fn klartext_auf_platte(pfad: &std::path::Path, nadel: &[u8]) -> bool {
    std::fs::read_dir(pfad).unwrap().flatten().any(|e| {
        let p = e.path();
        if p.is_dir() {
            return klartext_auf_platte(&p, nadel);
        }
        std::fs::read(&p)
            .map(|d| d.windows(nadel.len()).any(|w| w == nadel))
            .unwrap_or(false)
    })
}

async fn cache_namen(g: &Geraet) -> Vec<String> {
    g.k.offen_fuer_tests().await.tresor.namen("datei:").unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn dateien_senden_laden_quittieren() {
    let s = Testserver::starten().await;
    let (anna, bert, chat) = paar(&s, "anna", "bert").await;
    let (a, b) = (anna.k.clone(), bert.k.clone());
    let inhalt: Vec<u8> = b"GEHEIMER-DATEIINHALT-"
        .iter()
        .copied()
        .cycle()
        .take(300_000)
        .collect();
    let datei = NeueDatei {
        name: "../bild\u{202E}gpj.exe".into(),
        typ: "image/png".into(),
        inhalt: inhalt.clone(),
        vorschau: Some("data:image/jpeg;base64,AAAA".into()),
    };
    let zu_gross = NeueDatei {
        inhalt: vec![0; 25 * 1024 * 1024 + 1],
        ..datei.clone()
    };
    let f = a
        .datei_senden(chat.clone(), zu_gross, String::new(), false)
        .await
        .unwrap_err();
    assert_eq!(
        f.text(),
        "Die Datei ist zu groß (25,0 MB). Erlaubt sind höchstens 25 MB."
    );
    let n = a
        .datei_senden(chat.clone(), datei, "Foto".into(), false)
        .await
        .unwrap();
    let d = n.datei.unwrap();
    assert_eq!((d.name.as_str(), d.lokal), ("_bildgpj.exe", true));

    b.synchronisieren().await.unwrap();
    let m = b.nachrichten(chat.clone()).await.unwrap();
    let d = m[0].datei.clone().unwrap();
    assert_eq!(
        (m[0].text.as_str(), d.groesse, d.lokal),
        ("Foto", 300_000, false)
    );
    assert_eq!(d.vorschau.as_deref(), Some("data:image/jpeg;base64,AAAA"));
    assert_eq!(
        b.datei_laden(chat.clone(), m[0].id.clone()).await.unwrap(),
        inhalt
    );
    assert!(
        b.nachrichten(chat.clone()).await.unwrap()[0]
            .datei
            .as_ref()
            .unwrap()
            .lokal
    );
    // The single recipient device acked: the server dropped the blob.
    assert_eq!(
        s.z.db()
            .query_row("SELECT COUNT(*) FROM dateien", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    // Second load from the local copy (encrypted store).
    assert_eq!(
        b.datei_laden(chat.clone(), m[0].id.clone()).await.unwrap(),
        inhalt
    );
    // The decrypted copy exists only inside SQLCipher, never as plaintext on disk.
    assert!(!klartext_auf_platte(
        bert.verzeichnis.path(),
        b"GEHEIMER-DATEIINHALT"
    ));
    assert!(!klartext_auf_platte(
        anna.verzeichnis.path(),
        b"GEHEIMER-DATEIINHALT"
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn mehrere_bilder_bis_25_mb() {
    let s = Testserver::starten().await;
    let (anna, bert, chat) = paar(&s, "anna", "bert").await;
    let (a, b) = (anna.k.clone(), bert.k.clone());
    let bild = |n: u8, groesse: usize| NeueDatei {
        name: format!("bild{n}.jpg"),
        typ: "image/jpeg".into(),
        inhalt: vec![n; groesse],
        vorschau: None,
    };
    // 3 × 9 MB = 27 MB together: refused before anything is uploaded.
    let f = a
        .dateien_senden(
            chat.clone(),
            (1..=3).map(|n| bild(n, 9 * 1024 * 1024)).collect(),
            String::new(),
            false,
        )
        .await
        .unwrap_err();
    assert_eq!(
        f.text(),
        "Die Auswahl ist zusammen zu groß (27,0 MB). Erlaubt sind höchstens 25 MB pro Sendung."
    );
    assert_eq!(
        s.z.db()
            .query_row("SELECT COUNT(*) FROM dateien", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    let v = a
        .dateien_senden(
            chat.clone(),
            (1..=3).map(|n| bild(n, 1000)).collect(),
            "Urlaub".into(),
            false,
        )
        .await
        .unwrap();
    assert_eq!(v.len(), 3);
    assert!(v.iter().all(|n| !n.einmal));
    b.synchronisieren().await.unwrap();
    let m = b.nachrichten(chat.clone()).await.unwrap();
    let namen: Vec<_> = m
        .iter()
        .map(|n| {
            (
                n.datei.as_ref().unwrap().name.clone(),
                n.text.clone(),
                n.einmal,
            )
        })
        .collect();
    assert_eq!(
        namen,
        [
            ("bild1.jpg".into(), "Urlaub".into(), false),
            ("bild2.jpg".into(), String::new(), false),
            ("bild3.jpg".into(), String::new(), false),
        ]
    );
    // The einmal toggle of the preview applies to every image of the batch.
    let v = a
        .dateien_senden(
            chat.clone(),
            (4..=5).map(|n| bild(n, 1000)).collect(),
            String::new(),
            true,
        )
        .await
        .unwrap();
    assert!(v.iter().all(|n| n.einmal));
    b.synchronisieren().await.unwrap();
    let m = b.nachrichten(chat.clone()).await.unwrap();
    assert_eq!(m.iter().filter(|n| n.einmal).count(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn selbstloeschen_mit_dateicache() {
    let s = Testserver::starten().await;
    let (anna, bert, chat) = paar(&s, "anna", "bert").await;
    let (a, b) = (anna.k.clone(), bert.k.clone());
    let datei = NeueDatei {
        name: "a.txt".into(),
        typ: "text/plain".into(),
        inhalt: b"hallo".to_vec(),
        vorschau: None,
    };
    a.datei_senden(chat.clone(), datei, String::new(), false)
        .await
        .unwrap();
    a.senden(chat.clone(), "ungelesen".into(), false)
        .await
        .unwrap();
    b.synchronisieren().await.unwrap();
    let m = b.nachrichten(chat.clone()).await.unwrap();
    b.datei_laden(chat.clone(), m[0].id.clone()).await.unwrap();
    assert_eq!(cache_namen(&bert).await.len(), 1);
    // Only the file message is viewed (seen); the other stays unread.
    {
        let mut o = b.offen_fuer_tests().await;
        let name = klient::nachrichten::inhalt::chat_name(&chat);
        let mut c: klient::nachrichten::inhalt::Chat = o.tresor.lesen_json(&name).unwrap().unwrap();
        c.nachrichten[0].angesehen = Some(c.nachrichten[0].empfangen);
        o.tresor.schreiben_json(&name, &c).unwrap();
        let _ = &mut o;
    }
    assert!(m[0].loescht_in_ms > 23 * 3_600_000);
    // Default: 1 day after viewing, 4 days unread.
    b.uhr_vorstellen(24 * 3_600_000 + 1000);
    assert_eq!(b.fegen_fuer_tests().await.unwrap(), 1);
    let m = b.nachrichten(chat.clone()).await.unwrap();
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].text, "ungelesen");
    assert!(cache_namen(&bert).await.is_empty());
    b.uhr_vorstellen(3 * 24 * 3_600_000);
    assert_eq!(b.fegen_fuer_tests().await.unwrap(), 1);
    assert!(b.nachrichten(chat.clone()).await.unwrap().is_empty());

    // Per-chat rule for both sides: 1 hour after reading.
    let r = Regel {
        nach_ansehen: 3_600_000,
        ungesehen: 24 * 3_600_000,
    };
    a.chat_regel_setzen(chat.clone(), Some(r)).await.unwrap();
    b.synchronisieren().await.unwrap();
    assert_eq!(b.chat_regel(chat.clone()).await.unwrap(), r);
    let f = a
        .chat_regel_setzen(
            chat.clone(),
            Some(Regel {
                nach_ansehen: 1,
                ungesehen: 1,
            }),
        )
        .await
        .unwrap_err();
    assert_eq!(f.text(), "Diese Einstellung ist nicht erlaubt.");
}
