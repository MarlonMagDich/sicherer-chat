//! T08: contacts over QR, username request and code; safety numbers; key change pause.
mod gemeinsam;

use gemeinsam::{Geraet, Testserver};
use klient::KlientFehler;
use klient::kontakte::{self, Kontaktzustand, QrPruefung, Weg};
use klient::mitgliedsstand::Mitgliedsstand;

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

/// Anna's group „Runde“ with the contacts `mit`, joined by all; returns its id.
async fn runde(anna: &Geraet, mit: &[&Geraet]) -> String {
    let mut ids = Vec::new();
    for x in mit {
        let qr = x.k.eigener_kontakt_qr().await.unwrap();
        let k = anna.k.kontakt_qr_scannen(qr, false).await.unwrap();
        x.k.eingang_abholen().await.unwrap();
        ids.push(k.gruppe);
    }
    let g = anna
        .k
        .gruppe_anlegen("Runde".into(), ids)
        .await
        .unwrap()
        .gruppe;
    for x in mit {
        x.k.synchronisieren().await.unwrap();
    }
    g
}

/// Identity and relation of member `name` as `g` sees it.
async fn stand(g: &Geraet, gruppe: &str, name: &str) -> (String, Mitgliedsstand) {
    let a = g.k.gruppe(gruppe.to_owned()).await.unwrap();
    let m = a.mitglieder.into_iter().find(|m| m.name == name).unwrap();
    (m.identitaet, m.stand)
}

/// BA-41: the open app learns of the accepted request by push, without opening the new chat or
/// fetching by hand (nothing but the request itself touches the chat on this connection).
#[tokio::test(flavor = "multi_thread")]
async fn annahme_kommt_von_selbst() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let cara = s.konto("cara").await;
    let g = runde(&anna, &[&bert, &cara]).await;
    let (id_cara, _) = stand(&bert, &g, "cara").await;
    bert.k.mitglied_anfragen(g.clone(), id_cara).await.unwrap();
    // The app stays open for a while before the other side answers.
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    cara.k.eingang_abholen().await.unwrap();
    let (_, st) = stand(&cara, &g, "bert").await;
    let Mitgliedsstand::FragtAn { anfrage } = st else {
        panic!("{st:?}")
    };
    cara.k.anfrage_annehmen(anfrage).await.unwrap();
    for _ in 0..50 {
        if matches!(
            stand(&bert, &g, "cara").await.1,
            Mitgliedsstand::Kontakt { .. }
        ) {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    panic!("still „Angefragt“");
}

/// BA-41: added to a group while the app is open: its messages arrive by themselves too.
#[tokio::test(flavor = "multi_thread")]
async fn neue_gruppe_kommt_von_selbst() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    runde(&anna, &[&bert]).await;
    let bei_anna = anna.k.kontakte().await.unwrap().remove(0).gruppe;
    let g = anna
        .k
        .gruppe_anlegen("Neu".into(), vec![bei_anna])
        .await
        .unwrap()
        .gruppe;
    // Joined by push, then a message without any fetch by hand.
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    anna.k
        .senden(g.clone(), "Hallo".into(), false)
        .await
        .unwrap();
    for _ in 0..50 {
        if let Ok(n) = bert.k.nachrichten(g.clone()).await
            && n.iter().any(|n| n.text == "Hallo")
        {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    panic!("message not pushed");
}

/// BA-41: the first fetch of a new chat fails while the connection stays open: it is repeated, so
/// the accepted request and the messages of a new group still arrive by themselves.
#[tokio::test(flavor = "multi_thread")]
async fn neuer_chat_nach_gescheitertem_abruf() {
    use klient::relais::Stoerung;
    let warten = || tokio::time::sleep(std::time::Duration::from_millis(200));
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let cara = s.konto("cara").await;
    let g = runde(&anna, &[&bert, &cara]).await;
    let (id_cara, _) = stand(&bert, &g, "cara").await;

    bert.k.einwerfen_stoeren(Stoerung::AbholenScheitert);
    bert.k.mitglied_anfragen(g.clone(), id_cara).await.unwrap();
    let bei_anna = anna.k.kontakte().await.unwrap();
    let bei_anna = bei_anna.iter().find(|k| k.name == "bert").unwrap();
    let neu = anna
        .k
        .gruppe_anlegen("Neu".into(), vec![bei_anna.gruppe.clone()])
        .await
        .unwrap()
        .gruppe;
    let mut dabei = false;
    for _ in 0..50 {
        dabei = bert
            .k
            .gruppen()
            .await
            .unwrap()
            .iter()
            .any(|x| x.gruppe == neu);
        if dabei {
            break;
        }
        warten().await;
    }
    assert!(dabei, "never joined");
    // Both first fetches have failed by now.
    warten().await;
    bert.k.einwerfen_stoeren(Stoerung::Keine);
    assert!(bert.k.relais_verbunden_fuer_tests().await);

    cara.k.eingang_abholen().await.unwrap();
    let (_, st) = stand(&cara, &g, "bert").await;
    let Mitgliedsstand::FragtAn { anfrage } = st else {
        panic!("{st:?}")
    };
    cara.k.anfrage_annehmen(anfrage).await.unwrap();
    anna.k
        .senden(neu.clone(), "Hallo".into(), false)
        .await
        .unwrap();
    let (mut kontakt, mut nachricht) = (false, false);
    for _ in 0..50 {
        kontakt = matches!(
            stand(&bert, &g, "cara").await.1,
            Mitgliedsstand::Kontakt { .. }
        );
        nachricht = bert
            .k
            .nachrichten(neu.clone())
            .await
            .is_ok_and(|n| n.iter().any(|n| n.text == "Hallo"));
        if kontakt && nachricht {
            return;
        }
        warten().await;
    }
    panic!("accepted: {kontakt}, message: {nachricht}");
}

/// AE-28: every relation, the way from the request to the contact, a declined request.
#[tokio::test(flavor = "multi_thread")]
async fn mitglied_anfragen_und_stand() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let cara = s.konto("cara").await;
    let dora = s.konto("dora").await;
    let g = runde(&anna, &[&bert, &cara, &dora]).await;

    let (ich, st) = stand(&bert, &g, "bert").await;
    assert_eq!(st, Mitgliedsstand::Selbst);
    let f = bert.k.mitglied_anfragen(g.clone(), ich).await.unwrap_err();
    assert_eq!(f.text(), "Das bist du selbst.");
    let (id_anna, st) = stand(&bert, &g, "anna").await;
    assert!(matches!(st, Mitgliedsstand::Kontakt { .. }));
    let f = bert
        .k
        .mitglied_anfragen(g.clone(), id_anna)
        .await
        .unwrap_err();
    assert_eq!(f.text(), "anna ist schon ein Kontakt.");
    let f = bert
        .k
        .mitglied_anfragen(g.clone(), "AAAA".into())
        .await
        .unwrap_err();
    assert_eq!(f.text(), "Dieses Mitglied ist nicht in der Gruppe.");

    // Request: „Angefragt“ here, „hat angefragt“ there; accepted → contact on both sides, at
    // once with the announcement of the accepting side (receipts on).
    let (id_cara, st) = stand(&bert, &g, "cara").await;
    assert_eq!(st, Mitgliedsstand::Keiner);
    let k = bert
        .k
        .mitglied_anfragen(g.clone(), id_cara.clone())
        .await
        .unwrap();
    assert_eq!(
        (k.name.as_str(), k.zustand, k.weg),
        ("cara", Kontaktzustand::Unverifiziert, Weg::Name)
    );
    let angefragt = Mitgliedsstand::Angefragt {
        chat: k.gruppe.clone(),
    };
    bert.k.synchronisieren().await.unwrap();
    assert_eq!(stand(&bert, &g, "cara").await.1, angefragt);
    let f = bert
        .k
        .mitglied_anfragen(g.clone(), id_cara)
        .await
        .unwrap_err();
    assert_eq!(f.text(), "Du hast cara schon angefragt.");
    cara.k.eingang_abholen().await.unwrap();
    let (id_bert, st) = stand(&cara, &g, "bert").await;
    assert_eq!(
        st,
        Mitgliedsstand::FragtAn {
            anfrage: k.gruppe.clone()
        }
    );
    let f = cara
        .k
        .mitglied_anfragen(g.clone(), id_bert)
        .await
        .unwrap_err();
    assert_eq!(
        f.text(),
        "bert hat dich schon angefragt. Nimm die Anfrage an."
    );
    angenommen(&bert, &cara, &g, &k.gruppe).await;
    assert_eq!(
        cara.k.kontakte().await.unwrap()[1].zustand,
        Kontaktzustand::Unverifiziert
    );

    // Declined: nothing changes for the one who asked.
    let (id_dora, _) = stand(&bert, &g, "dora").await;
    let k = bert.k.mitglied_anfragen(g.clone(), id_dora).await.unwrap();
    dora.k.eingang_abholen().await.unwrap();
    let a = dora.k.anfragen().await.unwrap().remove(0);
    dora.k.anfrage_ablehnen(a.gruppe).await.unwrap();
    dora.k.synchronisieren().await.unwrap();
    bert.k.synchronisieren().await.unwrap();
    assert_eq!(
        stand(&bert, &g, "dora").await.1,
        Mitgliedsstand::Angefragt { chat: k.gruppe }
    );
    assert_eq!(stand(&dora, &g, "bert").await.1, Mitgliedsstand::Keiner);
}

/// `cara` accepts the request in `chat`; the one who asked (`bert`) sees a contact without
/// any message being sent.
async fn angenommen(bert: &Geraet, cara: &Geraet, g: &str, chat: &str) {
    cara.k.anfrage_annehmen(chat.to_owned()).await.unwrap();
    let kontakt = Mitgliedsstand::Kontakt {
        chat: chat.to_owned(),
    };
    assert_eq!(stand(cara, g, "bert").await.1, kontakt);
    for _ in 0..100 {
        bert.k.synchronisieren().await.unwrap();
        if stand(bert, g, "cara").await.1 == kontakt {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("acceptance never arrived");
}

/// The announcement goes out with read receipts off too; blocked and same-named members; a
/// second own device shows „Angefragt“ as well.
#[tokio::test(flavor = "multi_thread")]
async fn mitglied_quittungen_aus_und_blockiert() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let cara = s.konto("cara").await;
    let dora = s.konto("dora").await;
    let g = runde(&anna, &[&bert, &cara, &dora]).await;
    let bert2 = s.koppeln(&bert.k).await;
    bert2.k.synchronisieren().await.unwrap();
    cara.k.quittungen_setzen(false).await.unwrap();
    let (id, _) = stand(&bert, &g, "cara").await;
    let k = bert.k.mitglied_anfragen(g.clone(), id).await.unwrap();
    bert.k.synchronisieren().await.unwrap();
    bert2.k.synchronisieren().await.unwrap();
    let angefragt = Mitgliedsstand::Angefragt {
        chat: k.gruppe.clone(),
    };
    assert_eq!(stand(&bert2, &g, "cara").await.1, angefragt);
    cara.k.eingang_abholen().await.unwrap();
    angenommen(&bert, &cara, &g, &k.gruppe).await;
    angenommen_gesehen(&bert2, &g, &k.gruppe).await;

    // Blocked (Dora's request to Bert ended by blocking her).
    let (id_bert, _) = stand(&dora, &g, "bert").await;
    dora.k.mitglied_anfragen(g.clone(), id_bert).await.unwrap();
    bert.k.eingang_abholen().await.unwrap();
    let a = bert.k.anfragen().await.unwrap().remove(0);
    let kd = bert.k.anfrage_annehmen(a.gruppe).await.unwrap();
    bert.k.kontakt_blockieren(kd.gruppe).await.unwrap();
    let (id_dora, st) = stand(&bert, &g, "dora").await;
    assert_eq!(st, Mitgliedsstand::Blockiert);
    let f = bert
        .k
        .mitglied_anfragen(g.clone(), id_dora)
        .await
        .unwrap_err();
    assert_eq!(
        f.text(),
        "Du hast dora blockiert. Hebe zuerst die Blockierung auf."
    );

    // Another account that carries a contact's name.
    {
        let o = dora.k.offen_fuer_tests().await;
        let mut k = kontakte::zu_name(&o.tresor, "anna").unwrap().unwrap();
        k.identitaet = "AAAA".into();
        kontakte::speichern(&o.tresor, k).unwrap();
    }
    let (id, st) = stand(&dora, &g, "anna").await;
    assert_eq!(st, Mitgliedsstand::Namensgleich);
    let f = dora.k.mitglied_anfragen(g, id).await.unwrap_err();
    assert_eq!(
        f.text(),
        "Du hast schon einen anderen Kontakt mit dem Namen anna."
    );
}

/// A device paired while the request is open shows „Angefragt“, then the contact; one paired
/// after the acceptance shows the contact at once.
#[tokio::test(flavor = "multi_thread")]
async fn mitglied_anfrage_und_kopplung() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let cara = s.konto("cara").await;
    let g = runde(&anna, &[&bert, &cara]).await;
    let (id, _) = stand(&bert, &g, "cara").await;
    let k = bert.k.mitglied_anfragen(g.clone(), id).await.unwrap();
    let angefragt = Mitgliedsstand::Angefragt {
        chat: k.gruppe.clone(),
    };

    let bert2 = s.koppeln(&bert.k).await;
    for x in [&bert2, &bert, &bert2] {
        x.k.synchronisieren().await.unwrap();
        assert_eq!(stand(x, &g, "cara").await.1, angefragt);
    }
    cara.k.eingang_abholen().await.unwrap();
    angenommen(&bert, &cara, &g, &k.gruppe).await;
    angenommen_gesehen(&bert2, &g, &k.gruppe).await;

    let bert3 = s.koppeln(&bert.k).await;
    for x in [&bert3, &bert, &bert2, &bert3] {
        angenommen_gesehen(x, &g, &k.gruppe).await;
    }
}

async fn angenommen_gesehen(g: &Geraet, gruppe: &str, chat: &str) {
    g.k.synchronisieren().await.unwrap();
    assert_eq!(
        stand(g, gruppe, "cara").await.1,
        Mitgliedsstand::Kontakt {
            chat: chat.to_owned()
        }
    );
}

/// The server hands out another account's keys under the member's name: warning, and nothing
/// leaves the device. Also without network and with the account gone.
#[tokio::test(flavor = "multi_thread")]
async fn mitglied_anfragen_falscher_schluessel() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let (bert, _, netz) = s.konto_beobachtet("bert").await;
    let cara = s.konto("cara").await;
    let emil = s.konto("emil").await;
    let g = runde(&anna, &[&bert, &cara]).await;
    let (id, _) = stand(&bert, &g, "cara").await;

    netz.offline
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let f = bert
        .k
        .mitglied_anfragen(g.clone(), id.clone())
        .await
        .unwrap_err();
    assert!(matches!(f, KlientFehler::Netzwerk { .. }));
    netz.offline
        .store(false, std::sync::atomic::Ordering::SeqCst);

    let umbenennen = |von: &str, zu: &str| {
        s.z.db()
            .execute("UPDATE konten SET name = ?2 WHERE name = ?1", [von, zu])
            .unwrap()
    };
    assert_eq!(umbenennen("cara", "weg"), 1);
    let f = bert
        .k
        .mitglied_anfragen(g.clone(), id.clone())
        .await
        .unwrap_err();
    assert_eq!(f.text(), "Dieses Konto gibt es nicht mehr.");

    assert_eq!(umbenennen("emil", "cara"), 1);
    netz.gesendet.lock().unwrap().clear();
    let f = bert
        .k
        .mitglied_anfragen(g.clone(), id.clone())
        .await
        .unwrap_err();
    assert_eq!(
        f.text(),
        "Achtung: Der Server nennt für cara andere Schlüssel als die Gruppe. Die Anfrage wurde nicht gesendet."
    );
    let gesendet = netz.gesendet.lock().unwrap().clone();
    assert!(
        gesendet
            .iter()
            .any(|x| x.contains("/api/schluesselpakete/cara")),
        "the lookup itself is recorded"
    );
    assert!(
        !gesendet
            .iter()
            .any(|x| x.contains("gruppe_anlegen") || x.contains("\"anfrage\"")),
        "{gesendet:?}"
    );
    assert_eq!(stand(&bert, &g, "cara").await.1, Mitgliedsstand::Keiner);
    emil.k.eingang_abholen().await.unwrap();
    assert!(emil.k.anfragen().await.unwrap().is_empty());

    // Right key again: the request goes through.
    umbenennen("cara", "emil");
    umbenennen("weg", "cara");
    bert.k.mitglied_anfragen(g, id).await.unwrap();
    cara.k.eingang_abholen().await.unwrap();
    assert_eq!(cara.k.anfragen().await.unwrap().len(), 1);
}

/// Next sequence number of the group mailbox of chat `gruppe`: grows with every deposit.
async fn einwuerfe(s: &Testserver, g: &Geraet, gruppe: &str) -> i64 {
    let id = {
        let o = g.k.offen_fuer_tests().await;
        let t = klient::nachrichten::teilnahme::teilnahme(&o, gruppe).unwrap();
        klient::api::aus_b64(&t.postfach.id).unwrap()
    };
    s.z.db()
        .query_row(
            "SELECT naechste_seq FROM gruppen_postfaecher WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .unwrap()
}

/// Ids and texts of chat `gruppe`.
async fn zeilen(g: &Geraet, gruppe: &str) -> Vec<(String, String)> {
    let n = g.k.nachrichten(gruppe.to_owned()).await.unwrap();
    n.into_iter().map(|n| (n.id, n.text)).collect()
}

/// Blocked without ever accepting: the one who asks stays at „Angefragt“ and gets no signal;
/// the group they share carries nothing of it, an uninvolved member sees no request.
#[tokio::test(flavor = "multi_thread")]
async fn mitglied_anfrage_an_blockierende() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let dora = s.konto("dora").await;
    let g = runde(&anna, &[&bert, &dora]).await;
    // Dora blocks Bert; the app offers that only for a contact, so they were one before.
    let qr = bert.k.eigener_kontakt_qr().await.unwrap();
    let alt = dora.k.kontakt_qr_scannen(qr, false).await.unwrap().gruppe;
    bert.k.eingang_abholen().await.unwrap();
    dora.k.kontakt_blockieren(alt.clone()).await.unwrap();
    bert.k.kontakt_loeschen(alt).await.unwrap();
    let alle = [&anna, &bert, &dora];
    for _ in 0..2 {
        for x in alle {
            x.k.synchronisieren().await.unwrap();
        }
    }
    let vorher = einwuerfe(&s, &anna, &g).await;
    let mut verlaeufe = Vec::new();
    for x in alle {
        verlaeufe.push(zeilen(x, &g).await);
    }

    let (id, st) = stand(&bert, &g, "dora").await;
    assert_eq!(st, Mitgliedsstand::Keiner);
    let k = bert.k.mitglied_anfragen(g.clone(), id).await.unwrap();
    bert.k.synchronisieren().await.unwrap();
    let anfrage = einwuerfe(&s, &bert, &k.gruppe).await;
    for _ in 0..2 {
        for x in [&dora, &anna, &bert] {
            x.k.eingang_abholen().await.unwrap();
            x.k.synchronisieren().await.unwrap();
        }
    }
    assert_eq!(
        stand(&bert, &g, "dora").await.1,
        Mitgliedsstand::Angefragt {
            chat: k.gruppe.clone()
        }
    );
    assert_eq!(
        einwuerfe(&s, &bert, &k.gruppe).await,
        anfrage,
        "no signal from Dora"
    );
    assert!(bert.k.nachrichten(k.gruppe).await.unwrap().is_empty());
    assert_eq!(stand(&dora, &g, "bert").await.1, Mitgliedsstand::Blockiert);
    for x in [&dora, &anna] {
        assert!(x.k.anfragen().await.unwrap().is_empty());
    }
    assert_eq!(einwuerfe(&s, &anna, &g).await, vorher, "group untouched");
    for (x, v) in alle.iter().zip(verlaeufe) {
        assert_eq!(zeilen(x, &g).await, v);
    }
}
