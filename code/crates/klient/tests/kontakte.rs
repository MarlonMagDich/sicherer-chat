//! T08: contacts over QR, username request and code; safety numbers; key change pause.
mod gemeinsam;

use gemeinsam::Testserver;
use klient::KlientFehler;
use klient::kontakte::{self, Kontaktzustand, QrPruefung, Weg};

#[tokio::test(flavor = "multi_thread")]
async fn qr_name_und_code() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let cara = s.konto("cara").await;
    let (a, b, c) = (anna.k.clone(), bert.k.clone(), cara.k.clone());

    // QR in person: both sides verified.
    let qr = a.eigener_kontakt_qr().await.unwrap();
    let kb = b.kontakt_qr_scannen(qr.clone(), false).await.unwrap();
    assert_eq!(
        (kb.name.as_str(), kb.zustand, kb.weg),
        ("anna", Kontaktzustand::Verifiziert, Weg::Qr)
    );
    let neu = a.eingang_abholen().await.unwrap();
    assert_eq!(neu.len(), 1);
    assert_eq!(
        (neu[0].name.as_str(), neu[0].zustand),
        ("bert", Kontaktzustand::Verifiziert)
    );
    assert_eq!(neu[0].gruppe, kb.gruppe);
    // Same QR again: already a contact.
    let f = b.kontakt_qr_scannen(qr, false).await.unwrap_err();
    assert_eq!(f.text(), "anna ist schon ein Kontakt.");

    // QR from a photo: unverified on both sides.
    let qr = c.eigener_kontakt_qr().await.unwrap();
    assert_eq!(
        a.kontakt_qr_scannen(qr, true).await.unwrap().zustand,
        Kontaktzustand::Unverifiziert
    );
    let neu = c.eingang_abholen().await.unwrap();
    assert_eq!(
        (neu[0].name.as_str(), neu[0].zustand),
        ("anna", Kontaktzustand::Unverifiziert)
    );

    // Username request: lands under „Anfragen“; Ablehnen drops it silently, Annehmen adds.
    let dora = s.konto("dora").await;
    let d = dora.k.clone();
    d.kontakt_anfragen("bert".into()).await.unwrap();
    assert!(b.eingang_abholen().await.unwrap().is_empty());
    let anf = b.anfragen().await.unwrap();
    assert_eq!(anf.len(), 1);
    assert_eq!(anf[0].name, "dora");
    b.anfrage_ablehnen(anf[0].gruppe.clone()).await.unwrap();
    assert!(b.anfragen().await.unwrap().is_empty());
    c.kontakt_anfragen("bert".into()).await.unwrap();
    b.eingang_abholen().await.unwrap();
    let anf = b.anfragen().await.unwrap();
    let k = b.anfrage_annehmen(anf[0].gruppe.clone()).await.unwrap();
    assert_eq!(
        (k.name.as_str(), k.zustand, k.weg),
        ("cara", Kontaktzustand::Unverifiziert, Weg::Name)
    );

    // Code: creator joins automatically, unverified.
    let code = d.kontaktcode_erstellen().await.unwrap();
    // Own code: refused locally and not used up (FE-15).
    let f = d.kontaktcode_einloesen(code.clone()).await.unwrap_err();
    assert!(f.text().starts_with("Das ist dein eigener Code."));
    let k = a.kontaktcode_einloesen(code.to_lowercase()).await.unwrap();
    assert_eq!((k.name.as_str(), k.weg), ("dora", Weg::Code));
    let neu = d.eingang_abholen().await.unwrap();
    assert_eq!((neu[0].name.as_str(), neu[0].weg), ("anna", Weg::Code));
    let f = a.kontaktcode_einloesen(code).await.unwrap_err();
    assert_eq!(f.code(), Some("code_ungueltig"));
    assert!(f.text().starts_with("Dieser Code wurde schon benutzt."));
    let alt = "003s-z000-0000-0000-0000-0000-0000-0000";
    let f = a.kontaktcode_einloesen(alt.into()).await.unwrap_err();
    assert!(f.text().starts_with("Dieser Code ist abgelaufen."));
    let f = a.kontaktcode_einloesen("abc".into()).await.unwrap_err();
    assert!(f.text().starts_with("Das ist kein gültiger Kontaktcode."));

    // Errors in German.
    let f = a.kontakt_anfragen("anna".into()).await.unwrap_err();
    assert_eq!(f.text(), "Das bist du selbst.");
    let f = a.kontakt_anfragen("niemand".into()).await.unwrap_err();
    assert_eq!(f.text(), "Diesen Benutzernamen gibt es nicht.");
    let f = a
        .kontakt_qr_scannen("hallo".into(), false)
        .await
        .unwrap_err();
    assert!(matches!(f, KlientFehler::Eingabe { .. }));
    // A QR whose fingerprint does not match the name's keys sends nothing.
    let fremd = c
        .eigener_kontakt_qr()
        .await
        .unwrap()
        .replace("cara", "emil");
    let _emil = s.konto("emil").await;
    let f = a.kontakt_qr_scannen(fremd, false).await.unwrap_err();
    assert_eq!(
        f.text(),
        "Der QR-Code passt nicht zu den Schlüsseln dieses Kontos."
    );

    assert_eq!(
        a.kontakte()
            .await
            .unwrap()
            .iter()
            .map(|k| k.name.as_str())
            .collect::<Vec<_>>(),
        ["bert", "cara", "dora"]
    );
    assert_eq!(a.kontakte_suchen("AR".into()).await.unwrap().len(), 1);

    // Deleting a contact removes it locally and the group mailbox on the server.
    let g = a.kontakte().await.unwrap()[2].gruppe.clone();
    a.kontakt_loeschen(g).await.unwrap();
    assert_eq!(a.kontakte().await.unwrap().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn sicherheitsnummer_und_schluesselwechsel() {
    let s = Testserver::starten().await;
    let (anna, bert) = (s.konto("anna").await, s.konto("bert").await);
    let (a, b) = (anna.k.clone(), bert.k.clone());
    let ka = b
        .kontaktcode_einloesen(a.kontaktcode_erstellen().await.unwrap())
        .await
        .unwrap();
    let kb = a.eingang_abholen().await.unwrap().remove(0);

    let na = a.sicherheitsnummer(kb.gruppe.clone()).await.unwrap();
    let nb = b.sicherheitsnummer(ka.gruppe.clone()).await.unwrap();
    assert_eq!(na.bloecke, nb.bloecke);
    assert_eq!(na.bloecke.len(), 12);
    assert_ne!(na.qr, nb.qr, "QR texts carry the shower's fingerprint");
    assert_eq!(
        a.sicherheitsnummer_scannen(kb.gruppe.clone(), na.qr.clone())
            .await
            .unwrap(),
        QrPruefung::Eigener
    );
    assert_eq!(
        a.sicherheitsnummer_scannen(kb.gruppe.clone(), "x".into())
            .await
            .unwrap(),
        QrPruefung::Unbekannt
    );
    assert_eq!(
        a.sicherheitsnummer_scannen(kb.gruppe.clone(), nb.qr.clone())
            .await
            .unwrap(),
        QrPruefung::Passt
    );
    assert_eq!(
        a.kontakte().await.unwrap()[0].zustand,
        Kontaktzustand::Verifiziert
    );
    // Unchanged group: no key change.
    assert_eq!(
        a.schluessel_pruefen().await.unwrap()[0].zustand,
        Kontaktzustand::Verifiziert
    );

    // The group shows another identity than the stored one (simulated by a stored stale
    // identity): paused until „Bestätigen“, then unverified.
    {
        let o = a.offen_fuer_tests().await;
        let mut k = kontakte::zu_gruppe(&o.tresor, &kb.gruppe).unwrap().unwrap();
        k.identitaet = "AAAA".into();
        kontakte::speichern(&o.tresor, k).unwrap();
    }
    let k = a.schluessel_pruefen().await.unwrap().remove(0);
    assert_eq!(k.zustand, Kontaktzustand::SchluesselGeaendert);
    assert!(k.pausiert);
    assert!(
        a.als_verifiziert_markieren(kb.gruppe.clone())
            .await
            .is_err()
    );
    let k = a
        .schluesselwechsel_bestaetigen(kb.gruppe.clone())
        .await
        .unwrap();
    assert_eq!(
        (k.zustand, k.pausiert, k.geraete),
        (Kontaktzustand::Unverifiziert, false, 1)
    );
    assert_eq!(
        a.als_verifiziert_markieren(kb.gruppe)
            .await
            .unwrap()
            .zustand,
        Kontaktzustand::Verifiziert
    );
}
