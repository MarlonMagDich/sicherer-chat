//! BA-19/T07–T09 (AE-09): emergency passphrase, failed-attempt counter, remote wipe.
mod gemeinsam;

use gemeinsam::{Geraet, PASSPHRASE, Testserver};

/// Generator format (AE-19): 12 list words and a number.
const NOTFALL: &str = "Wolke Hafen Ziege 42 Spiegel Ofen Kran Adler Brot Kerze Fluss Tanne Mond";

async fn kontakt(a: &Geraet, b: &Geraet) -> String {
    let qr = a.k.eigener_kontakt_qr().await.unwrap();
    let k = b.k.kontakt_qr_scannen(qr, false).await.unwrap();
    a.k.eingang_abholen().await.unwrap();
    k.gruppe
}

/// Files left in the app directory (recursive).
fn dateien(g: &Geraet) -> Vec<String> {
    fn sammeln(p: &std::path::Path, aus: &mut Vec<String>) {
        for e in std::fs::read_dir(p).unwrap().flatten() {
            if e.path().is_dir() {
                sammeln(&e.path(), aus);
            } else {
                aus.push(e.file_name().to_string_lossy().into_owned());
            }
        }
    }
    let mut aus = Vec::new();
    sammeln(g.verzeichnis.path(), &mut aus);
    aus
}

fn geraete_des_kontos(s: &Testserver, name: &str) -> i64 {
    s.z.db()
        .query_row(
            "SELECT COUNT(*) FROM geraete g JOIN konten k ON k.id = g.konto WHERE k.name = ?1",
            [name],
            |r| r.get(0),
        )
        .unwrap()
}

/// Own-account leaves in group `g` as seen by `beobachter`.
async fn blaetter(beobachter: &Geraet, g: &str, identitaet: &[u8]) -> usize {
    let mut o = beobachter.k.offen_fuer_tests().await;
    let id = klient::api::aus_b64(g).unwrap();
    o.kern
        .mitglieder(&id)
        .unwrap()
        .into_iter()
        .filter(|m| m.identitaet == identitaet)
        .count()
}

#[tokio::test(flavor = "multi_thread")]
async fn notfall_passphrase_loescht_alles() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let cara = s.konto("cara").await;
    let (a, b) = (anna.k.clone(), bert.k.clone());
    a.geraet_einrichten().await.unwrap();
    let ab = kontakt(&anna, &bert).await;
    let ac = kontakt(&anna, &cara).await;
    let g = a
        .gruppe_anlegen("G".into(), vec![ab.clone(), ac])
        .await
        .unwrap()
        .gruppe;
    b.synchronisieren().await.unwrap();
    a.senden(ab.clone(), "geheim".into(), false).await.unwrap();

    assert!(!a.notfall_eingerichtet().unwrap());
    // Only a generated emergency passphrase is accepted (AE-19).
    let f = a
        .notfall_setzen(
            PASSPHRASE.into(),
            "Wolke Hafen Ziege Spiegel Ofen Kran".into(),
        )
        .await
        .unwrap_err();
    assert!(matches!(f, klient::KlientFehler::Eingabe { .. }), "{f:?}");
    assert!(
        a.notfall_setzen("falsch".into(), NOTFALL.into())
            .await
            .is_err()
    );
    a.notfall_setzen(PASSPHRASE.into(), NOTFALL.into())
        .await
        .unwrap();
    assert!(a.notfall_eingerichtet().unwrap());
    let f = a
        .passphrase_aendern(PASSPHRASE.into(), NOTFALL.into())
        .await
        .unwrap_err();
    assert_eq!(
        f.text(),
        "Die Passphrase muss sich von der Notfall-Passphrase unterscheiden."
    );
    // The normal passphrase still opens the real store.
    a.sperren().await;
    a.clone()
        .entsperren_mit_passphrase(PASSPHRASE.into())
        .await
        .unwrap();
    assert_eq!(a.kontakte().await.unwrap().len(), 2);
    let anna_id = a.offen_fuer_tests().await.kern.identitaet().unwrap();
    a.sperren().await;

    // Emergency passphrase: looks unlocked, shows nothing, acts like offline.
    a.clone()
        .entsperren_mit_passphrase(NOTFALL.into())
        .await
        .unwrap();
    assert!(a.ist_offen().await);
    assert!(a.kontakte().await.unwrap().is_empty());
    assert!(a.anfragen().await.unwrap().is_empty());
    assert!(a.chats().await.unwrap().is_empty());
    assert!(a.gruppen().await.unwrap().is_empty());
    let f = a.senden(ab.clone(), "x".into(), false).await.unwrap_err();
    assert_eq!(f, klient::fehler::KlientFehler::netzwerk());
    a.loeschung_abwarten().await;

    // Nothing of the account is left on the device, the platform key is gone, the server
    // forgot the device, and the group commits the device's leave.
    assert!(dateien(&anna).is_empty(), "{:?}", dateien(&anna));
    assert!(anna.plattform.schluessel.lock().unwrap().is_none());
    assert!(!a.eingerichtet());
    assert_eq!(geraete_des_kontos(&s, "anna"), 0);
    b.synchronisieren().await.unwrap();
    cara.k.synchronisieren().await.unwrap();
    b.synchronisieren().await.unwrap();
    assert_eq!(blaetter(&bert, &g, &anna_id).await, 0);
    // The group goes on without her.
    b.senden(g.clone(), "weiter".into(), false).await.unwrap();
    cara.k.synchronisieren().await.unwrap();
    assert!(
        cara.k
            .nachrichten(g)
            .await
            .unwrap()
            .iter()
            .any(|n| n.text == "weiter")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn fehlversuche_warten_und_loeschen() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let a = anna.k.clone();
    a.sperren().await;
    for i in 1..=4 {
        let f = a
            .clone()
            .entsperren_mit_passphrase("falsch".into())
            .await
            .unwrap_err();
        assert_eq!(f.text(), "Die Passphrase ist falsch.", "{i}");
    }
    let f = a
        .clone()
        .entsperren_mit_passphrase("falsch".into())
        .await
        .unwrap_err();
    assert_eq!(
        f.text(),
        "Die Passphrase ist falsch. Zu viele Fehlversuche. Versuche es in 30 Sekunden wieder."
    );
    assert_eq!(a.fehlversuche().anzahl, 5);
    // Even the right passphrase waits.
    let f = a
        .clone()
        .entsperren_mit_passphrase(PASSPHRASE.into())
        .await
        .unwrap_err();
    assert_eq!(
        f.text(),
        "Zu viele Fehlversuche. Versuche es in 30 Sekunden wieder."
    );
    a.uhr_vorstellen(30_001);
    a.clone()
        .entsperren_mit_passphrase(PASSPHRASE.into())
        .await
        .unwrap();
    assert_eq!(a.fehlversuche().anzahl, 0);

    // Wipe after 5 failures (setting survives the reset, readable while locked).
    assert!(
        a.clone()
            .fehlversuche_loeschen_setzen(Some(7))
            .await
            .is_err()
    );
    a.clone()
        .fehlversuche_loeschen_setzen(Some(5))
        .await
        .unwrap();
    a.sperren().await;
    assert_eq!(a.fehlversuche().loeschen_nach, Some(5));
    for _ in 1..=4 {
        a.clone()
            .entsperren_mit_passphrase("falsch".into())
            .await
            .unwrap_err();
    }
    assert_eq!(
        a.fehlversuche().hinweis,
        "Beim nächsten Fehlversuch werden alle Daten auf diesem Gerät gelöscht."
    );
    let f = a
        .clone()
        .entsperren_mit_passphrase("falsch".into())
        .await
        .unwrap_err();
    assert_eq!(
        f.text(),
        "Zu viele Fehlversuche. Alle Daten auf diesem Gerät wurden gelöscht."
    );
    assert!(dateien(&anna).is_empty(), "{:?}", dateien(&anna));
    assert!(!a.eingerichtet());
}

#[tokio::test(flavor = "multi_thread")]
async fn fernloeschen_in_einzel_und_gruppenchat() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let cara = s.konto("cara").await;
    let (a, b) = (anna.k.clone(), bert.k.clone());
    let ab = kontakt(&anna, &bert).await;
    let ac = kontakt(&anna, &cara).await;
    let g = a
        .gruppe_anlegen("G".into(), vec![ab.clone(), ac])
        .await
        .unwrap()
        .gruppe;
    b.synchronisieren().await.unwrap();
    cara.k.synchronisieren().await.unwrap();
    let anna2 = s.koppeln(&a).await;
    let a2 = anna2.k.clone();
    a2.synchronisieren().await.unwrap();
    b.synchronisieren().await.unwrap();
    let anna_id = a.offen_fuer_tests().await.kern.identitaet().unwrap();
    assert_eq!(blaetter(&bert, &ab, &anna_id).await, 2);
    assert_eq!(blaetter(&bert, &g, &anna_id).await, 2);
    assert_eq!(geraete_des_kontos(&s, "anna"), 2);

    let ziel = a2
        .geraete()
        .await
        .unwrap()
        .into_iter()
        .find(|x| x.dieses)
        .unwrap()
        .geraet;
    let ich = a
        .geraete()
        .await
        .unwrap()
        .into_iter()
        .find(|x| x.dieses)
        .unwrap();
    let f = a.geraet_fernloeschen(ich.geraet).await.unwrap_err();
    assert_eq!(
        f.text(),
        "Dieses Gerät kannst du hier nicht aus der Ferne löschen."
    );
    // A command signed by another account is dropped.
    {
        let bo = b.offen_fuer_tests().await;
        let fremd = bo
            .kern
            .loeschbefehl_erstellen(&klient::api::aus_b64(&ziel).unwrap().try_into().unwrap(), 1)
            .unwrap();
        let o = a2.offen_fuer_tests().await;
        assert!(o.kern.loeschbefehl_pruefen(&fremd).is_err());
    }
    a.geraet_fernloeschen(ziel).await.unwrap();
    let _ = a2.eingang_abholen().await;
    a2.loeschung_abwarten().await;
    assert!(dateien(&anna2).is_empty(), "{:?}", dateien(&anna2));
    assert!(!a2.ist_offen().await && !a2.eingerichtet());
    assert_eq!(geraete_des_kontos(&s, "anna"), 1);

    // 1:1: the remaining own device removes the leaf on its next sync; group: a member
    // commits the device's leave proposal.
    a.synchronisieren().await.unwrap();
    b.synchronisieren().await.unwrap();
    cara.k.synchronisieren().await.unwrap();
    b.synchronisieren().await.unwrap();
    assert_eq!(blaetter(&bert, &ab, &anna_id).await, 1);
    assert_eq!(blaetter(&bert, &g, &anna_id).await, 1);
    // Anna's first device goes on in both chats.
    b.senden(ab.clone(), "noch da?".into(), false)
        .await
        .unwrap();
    b.senden(g.clone(), "Gruppe noch da?".into(), false)
        .await
        .unwrap();
    a.synchronisieren().await.unwrap();
    assert!(
        a.nachrichten(ab)
            .await
            .unwrap()
            .iter()
            .any(|n| n.text == "noch da?")
    );
    assert!(
        a.nachrichten(g)
            .await
            .unwrap()
            .iter()
            .any(|n| n.text == "Gruppe noch da?")
    );
}

/// BA-21 T06: removal from another own device with an account-signed command; the lost device
/// gets the queued wipe command at its next login and wipes; its leaves leave 1:1 and group.
#[tokio::test(flavor = "multi_thread")]
async fn entfernen_mit_loeschauftrag_in_einzel_und_gruppenchat() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let cara = s.konto("cara").await;
    let (a, b) = (anna.k.clone(), bert.k.clone());
    let ab = kontakt(&anna, &bert).await;
    let ac = kontakt(&anna, &cara).await;
    let g = a
        .gruppe_anlegen("G".into(), vec![ab.clone(), ac])
        .await
        .unwrap()
        .gruppe;
    b.synchronisieren().await.unwrap();
    cara.k.synchronisieren().await.unwrap();
    let anna2 = s.koppeln(&a).await;
    let a2 = anna2.k.clone();
    a2.synchronisieren().await.unwrap();
    b.synchronisieren().await.unwrap();
    let anna_id = a.offen_fuer_tests().await.kern.identitaet().unwrap();
    assert_eq!(blaetter(&bert, &ab, &anna_id).await, 2);
    assert_eq!(blaetter(&bert, &g, &anna_id).await, 2);

    let id = a
        .geraete()
        .await
        .unwrap()
        .into_iter()
        .find(|x| !x.dieses)
        .unwrap()
        .id;
    a.geraet_entfernen(id).await.unwrap();
    assert_eq!(geraete_des_kontos(&s, "anna"), 1);
    let auftraege: i64 =
        s.z.db()
            .query_row("SELECT COUNT(*) FROM loeschauftraege", [], |r| r.get(0))
            .unwrap();
    assert_eq!(auftraege, 1);

    // The lost device comes online: its login yields the wipe command, it wipes itself.
    assert!(a2.synchronisieren().await.is_err());
    let _ = a2.synchronisieren().await;
    a2.loeschung_abwarten().await;
    assert!(dateien(&anna2).is_empty(), "{:?}", dateien(&anna2));
    assert!(!a2.ist_offen().await && !a2.eingerichtet());

    // The issuing device committed Remove in every chat.
    b.synchronisieren().await.unwrap();
    cara.k.synchronisieren().await.unwrap();
    b.synchronisieren().await.unwrap();
    assert_eq!(blaetter(&bert, &ab, &anna_id).await, 1);
    assert_eq!(blaetter(&bert, &g, &anna_id).await, 1);
    b.senden(g.clone(), "ohne das alte Gerät".into(), false)
        .await
        .unwrap();
    a.synchronisieren().await.unwrap();
    assert!(
        a.nachrichten(g)
            .await
            .unwrap()
            .iter()
            .any(|n| n.text == "ohne das alte Gerät")
    );
}
