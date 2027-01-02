//! BA-19/T06 (AE-04): one-time view – gone after viewing (store and cache), multi-device sync,
//! groups, attachments; server traffic indistinguishable from normal messages.
mod gemeinsam;

use gemeinsam::{Geraet, Testserver};
use klient::dateien::NeueDatei;

async fn kontakt(a: &Geraet, b: &Geraet) -> String {
    let qr = a.k.eigener_kontakt_qr().await.unwrap();
    let k = b.k.kontakt_qr_scannen(qr, false).await.unwrap();
    a.k.eingang_abholen().await.unwrap();
    k.gruppe
}

/// Raw store records containing `nadel` (decrypted view of the store).
async fn im_speicher(g: &Geraet, nadel: &str) -> Vec<String> {
    let o = g.k.offen_fuer_tests().await;
    o.tresor
        .namen("")
        .unwrap()
        .into_iter()
        .filter(|n| {
            o.tresor
                .lesen(n)
                .unwrap()
                .is_some_and(|d| d.windows(nadel.len()).any(|w| w == nadel.as_bytes()))
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn einmal_text_und_mehrere_geraete() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    let (a, b) = (anna.k.clone(), bert.k.clone());
    let bert2 = s.koppeln(&b).await;
    let b2 = bert2.k.clone();
    b2.synchronisieren().await.unwrap();

    let n = a
        .senden(chat.clone(), "Streng geheim 4711".into(), true)
        .await
        .unwrap();
    // The sender keeps only the placeholder.
    assert!(n.einmal && n.text.is_empty());
    assert!(im_speicher(&anna, "Streng geheim 4711").await.is_empty());

    b.synchronisieren().await.unwrap();
    b2.synchronisieren().await.unwrap();
    let m = b.nachrichten(chat.clone()).await.unwrap();
    assert_eq!(m.len(), 1);
    assert!(m[0].einmal && !m[0].geoeffnet && m[0].text.is_empty());
    let id = m[0].id.clone();
    let offen = b.einmal_oeffnen(chat.clone(), id.clone()).await.unwrap();
    assert_eq!(offen.text, "Streng geheim 4711");
    // Shown while open.
    assert_eq!(
        b.nachrichten(chat.clone()).await.unwrap()[0].text,
        "Streng geheim 4711"
    );
    b.einmal_schliessen(chat.clone(), id.clone()).await.unwrap();
    let m = b.nachrichten(chat.clone()).await.unwrap();
    assert!(m[0].geoeffnet && m[0].text.is_empty());
    assert!(im_speicher(&bert, "Streng geheim 4711").await.is_empty());
    let f = b
        .einmal_oeffnen(chat.clone(), id.clone())
        .await
        .unwrap_err();
    assert_eq!(f.text(), "Diese Einmal-Nachricht wurde schon geöffnet.");

    // The other own device deletes it too (Konto-Gruppe item and chat receipt).
    b2.synchronisieren().await.unwrap();
    let m = b2.nachrichten(chat.clone()).await.unwrap();
    assert!(m[0].geoeffnet && m[0].text.is_empty());
    assert!(im_speicher(&bert2, "Streng geheim 4711").await.is_empty());
    assert!(b2.einmal_oeffnen(chat.clone(), id.clone()).await.is_err());

    // The sender learns „geöffnet“ from the encrypted receipt.
    a.synchronisieren().await.unwrap();
    let m = a.nachrichten(chat.clone()).await.unwrap();
    assert!(m[0].geoeffnet);
    assert_eq!(m[0].geoeffnet_von, vec!["bert".to_owned()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn einmal_offen_gelassen_wird_beim_entsperren_geschlossen() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    let b = bert.k.clone();
    anna.k
        .senden(chat.clone(), "nur einmal".into(), true)
        .await
        .unwrap();
    b.synchronisieren().await.unwrap();
    let id = b.nachrichten(chat.clone()).await.unwrap()[0].id.clone();
    b.einmal_oeffnen(chat.clone(), id).await.unwrap();
    b.sperren().await;
    b.clone()
        .entsperren_mit_passphrase(gemeinsam::PASSPHRASE.into())
        .await
        .unwrap();
    let m = b.nachrichten(chat.clone()).await.unwrap();
    assert!(m[0].geoeffnet && m[0].text.is_empty());
    assert!(im_speicher(&bert, "nur einmal").await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn einmal_datei_und_gruppe() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let cara = s.konto("cara").await;
    let ab = kontakt(&anna, &bert).await;
    let ac = kontakt(&anna, &cara).await;
    let (a, b, c) = (anna.k.clone(), bert.k.clone(), cara.k.clone());
    let g = a
        .gruppe_anlegen("G".into(), vec![ab, ac])
        .await
        .unwrap()
        .gruppe;
    b.synchronisieren().await.unwrap();
    c.synchronisieren().await.unwrap();

    let datei = NeueDatei {
        name: "foto.jpg".into(),
        typ: "image/jpeg".into(),
        inhalt: b"BILDDATEN-EINMAL".repeat(100),
        vorschau: None,
    };
    let n = a
        .datei_senden(g.clone(), datei.clone(), "Bild".into(), true)
        .await
        .unwrap();
    assert!(n.einmal && n.datei.is_none());
    assert!(im_speicher(&anna, "BILDDATEN-EINMAL").await.is_empty());

    for (k, geraet) in [(&b, &bert), (&c, &cara)] {
        k.synchronisieren().await.unwrap();
        let mut m = k.nachrichten(g.clone()).await.unwrap();
        m.retain(|n| !n.system);
        // Placeholder: neither caption nor file details before opening.
        assert!(m[0].einmal && m[0].datei.is_none() && m[0].text.is_empty());
        let f = k.datei_laden(g.clone(), m[0].id.clone()).await.unwrap_err();
        assert_eq!(
            f.text(),
            "Einmal-Nachrichten werden mit „Öffnen“ angezeigt."
        );
        let o = k.einmal_oeffnen(g.clone(), m[0].id.clone()).await.unwrap();
        assert_eq!(
            (o.text.as_str(), o.dateiname.as_deref()),
            ("Bild", Some("foto.jpg"))
        );
        assert_eq!(o.datei.unwrap(), datei.inhalt);
        k.einmal_schliessen(g.clone(), m[0].id.clone())
            .await
            .unwrap();
        assert!(im_speicher(geraet, "BILDDATEN-EINMAL").await.is_empty());
        assert!(
            geraet
                .k
                .offen_fuer_tests()
                .await
                .tresor
                .namen("datei:")
                .unwrap()
                .is_empty()
        );
    }
    a.synchronisieren().await.unwrap();
    let mut m = a.nachrichten(g.clone()).await.unwrap();
    m.retain(|n| !n.system);
    let mut von = m[0].geoeffnet_von.clone();
    von.sort();
    assert_eq!(von, vec!["bert".to_owned(), "cara".to_owned()]);
}

/// AE-21: voice messages (encrypted file with length), normal and one-time.
#[tokio::test(flavor = "multi_thread")]
async fn sprachnachricht_normal_und_einmal() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let g = kontakt(&anna, &bert).await;
    let (a, b) = (anna.k.clone(), bert.k.clone());
    let bert2 = s.koppeln(&b).await;
    let b2 = bert2.k.clone();
    b2.synchronisieren().await.unwrap();
    let ton = b"AAC-SPRACHE-".repeat(500);

    let f = a
        .sprachnachricht_senden(g.clone(), ton.clone(), "audio/mp4".into(), 301, false)
        .await
        .unwrap_err();
    assert_eq!(
        f.text(),
        "Sprachnachrichten dürfen höchstens 5 Minuten lang sein."
    );

    let n = a
        .sprachnachricht_senden(g.clone(), ton.clone(), "audio/mp4".into(), 42, false)
        .await
        .unwrap();
    let d = n.datei.unwrap();
    assert_eq!(
        (d.typ.as_str(), d.dauer, d.lokal),
        ("audio/mp4", Some(42), true)
    );
    b.synchronisieren().await.unwrap();
    let m = b.nachrichten(g.clone()).await.unwrap();
    let d = m[0].datei.clone().unwrap();
    assert_eq!(
        (d.name.as_str(), d.dauer),
        ("sprachnachricht.m4a", Some(42))
    );
    assert_eq!(
        b.datei_laden(g.clone(), m[0].id.clone()).await.unwrap(),
        ton
    );

    // One-time: the sender keeps no copy, the recipient's copy is gone after closing.
    let n = a
        .sprachnachricht_senden(
            g.clone(),
            b"EINMAL-TON".repeat(300),
            "audio/mp4".into(),
            7,
            true,
        )
        .await
        .unwrap();
    assert!(n.einmal && n.datei.is_none());
    assert!(im_speicher(&anna, "EINMAL-TON").await.is_empty());
    b.synchronisieren().await.unwrap();
    let m = b.nachrichten(g.clone()).await.unwrap();
    let e = m.iter().find(|x| x.einmal).unwrap();
    let o = b.einmal_oeffnen(g.clone(), e.id.clone()).await.unwrap();
    assert_eq!(
        (o.dateityp.as_deref(), o.dauer),
        (Some("audio/mp4"), Some(7))
    );
    b.einmal_schliessen(g.clone(), e.id.clone()).await.unwrap();
    assert!(im_speicher(&bert, "EINMAL-TON").await.is_empty());
    // Played on one device = gone on every own device.
    b2.synchronisieren().await.unwrap();
    let m = b2.nachrichten(g.clone()).await.unwrap();
    let e2 = m.iter().find(|x| x.id == e.id).unwrap();
    assert!(e2.geoeffnet && e2.datei.is_none());
    assert!(b2.einmal_oeffnen(g.clone(), e.id.clone()).await.is_err());
    assert!(im_speicher(&bert2, "EINMAL-TON").await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn server_sieht_keinen_unterschied() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let (bert, _, netz) = s.konto_beobachtet("bert").await;
    let chat = kontakt(&anna, &bert).await;
    // Bert is offline: the items stay on the server. Otherwise his client gets them pushed live
    // and acknowledges them, which deletes them.
    netz.offline
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let a = anna.k.clone();
    let mut groessen = Vec::new();
    for einmal in [false, true, false, true] {
        a.senden(chat.clone(), "Treffen um acht am Tor".into(), einmal)
            .await
            .unwrap();
        let (laenge, commit, erwartet): (i64, i64, i64) =
            s.z.db()
                .query_row(
                    "SELECT length(daten), ist_commit, erwartet FROM nachrichten
                 ORDER BY rowid DESC LIMIT 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap();
        groessen.push((laenge, commit, erwartet));
    }
    assert!(groessen.windows(2).all(|w| w[0] == w[1]), "{groessen:?}");
}
