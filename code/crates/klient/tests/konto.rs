//! T04/T05/T07: registration, unlock factors, auto-lock wipe, invites, account deletion.
mod gemeinsam;

use gemeinsam::{PASSPHRASE, Testserver};
use klient::KlientFehler;
use klient::entsperren::Entsperrart;
use klient::netz::Methode;
use klient::sperre::Sperrzeit;

#[tokio::test(flavor = "multi_thread")]
async fn registrieren_sperren_entsperren() {
    let s = Testserver::starten().await;
    let g = s.geraet();
    let k = g.k.clone();
    assert!(!k.eingerichtet());

    // Rules and invite are checked before anything is stored.
    let f = k
        .clone()
        .registrieren("Anna".into(), s.einladung(), PASSPHRASE.into())
        .await
        .unwrap_err();
    assert!(matches!(f, KlientFehler::Eingabe { .. }));
    let f = k
        .clone()
        .registrieren("anna".into(), s.einladung(), "passwort1234".into())
        .await
        .unwrap_err();
    assert!(f.text().contains("häufiges Passwort"), "{f}");
    let f = k
        .clone()
        .registrieren("anna".into(), "FALSCH".into(), PASSPHRASE.into())
        .await
        .unwrap_err();
    assert_eq!(f.code(), Some("einladung_ungueltig"));
    assert!(!k.eingerichtet());

    let e = s.einladung();
    assert!(k.name_frei("anna".into(), e.clone()).await.unwrap());
    k.clone()
        .registrieren("anna".into(), e, PASSPHRASE.into())
        .await
        .unwrap();
    assert!(k.eingerichtet() && k.ist_offen().await);
    assert_eq!(k.benutzername().await.unwrap(), "anna");
    assert!(k.einstellungen().await.unwrap().einfuehrung_offen);
    // Key packages are topped up in the background after registration.
    let mut voll = false;
    for _ in 0..50 {
        let n = {
            let mut o = k.offen_fuer_tests().await;
            k.api_fuer_tests()
                .mit(&mut o, Methode::Get, "/api/schluesselpakete", None)
                .await
                .unwrap()
        };
        if n["schluesselpakete"] == 100 && n["reserve"] == true {
            voll = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(voll, "100 key packages and last resort uploaded");

    k.sperren().await;
    assert!(!k.ist_offen().await);
    assert!(matches!(
        k.benutzername().await,
        Err(KlientFehler::Gesperrt { .. })
    ));
    let f = k
        .clone()
        .entsperren_mit_passphrase("falsch falsch falsch".into())
        .await
        .unwrap_err();
    assert_eq!(f.text(), "Die Passphrase ist falsch.");
    k.clone()
        .entsperren_mit_passphrase(PASSPHRASE.into())
        .await
        .unwrap();
    assert_eq!(k.benutzername().await.unwrap(), "anna");

    // Device key and passkey as additional factors, each unlocks alone.
    k.geraet_einrichten().await.unwrap();
    let pk = k.passkey_hinzufuegen("YubiKey".into()).await.unwrap();
    assert_eq!(k.entsperrwege().unwrap().len(), 3);
    k.sperren().await;
    k.clone().entsperren_mit_geraet().await.unwrap();
    k.sperren().await;
    let id = g
        .passkeys
        .geheimnisse
        .lock()
        .unwrap()
        .keys()
        .next()
        .unwrap()
        .clone();
    *g.passkeys.naechster.lock().unwrap() = Some(id);
    k.clone().entsperren_mit_passkey().await.unwrap();
    k.entsperrweg_entfernen(pk).await.unwrap();
    let pw = k
        .entsperrwege()
        .unwrap()
        .into_iter()
        .find(|w| w.art == Entsperrart::Passphrase)
        .unwrap();
    assert!(k.entsperrweg_entfernen(pw.id).await.is_err());
    k.sperren().await;
    assert!(k.clone().entsperren_mit_passkey().await.is_err());
    k.clone().entsperren_mit_geraet().await.unwrap();

    // Passphrase change (AE-19): only a generated one is accepted, the old one must be right,
    // then only the new one opens.
    let neu = klient::passphrase::passphrase_erzeugen().text;
    let f = k
        .passphrase_aendern(PASSPHRASE.into(), "Neue Tanne Kerze Fluss Mond Ofen".into())
        .await
        .unwrap_err();
    assert!(matches!(f, KlientFehler::Eingabe { .. }), "{f:?}");
    assert!(
        k.passphrase_aendern("falsch".into(), neu.clone())
            .await
            .is_err()
    );
    k.passphrase_aendern(PASSPHRASE.into(), neu.clone())
        .await
        .unwrap();
    let f = k
        .notfall_setzen(neu.clone(), neu.clone())
        .await
        .unwrap_err();
    assert_eq!(
        f.text(),
        "Die Notfall-Passphrase muss sich von deiner Passphrase unterscheiden."
    );
    k.sperren().await;
    assert!(
        k.clone()
            .entsperren_mit_passphrase(PASSPHRASE.into())
            .await
            .is_err()
    );
    k.clone().entsperren_mit_passphrase(neu).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn sperren_wischt_schluessel() {
    let s = Testserver::starten().await;
    let g = s.konto("bert").await;
    let mut o = g.k.offen_fuer_tests().await;
    // Make sure a server session exists.
    g.k.api_fuer_tests()
        .mit(&mut o, Methode::Get, "/api/geraete", None)
        .await
        .unwrap();
    assert!(o.server.token().is_some());
    assert_ne!(o.schluessel.bytes(), &[0u8; 32]);
    assert!(!o.daten.postfach_token.is_empty());
    o.wischen();
    assert_eq!(o.schluessel.bytes(), &[0u8; 32]);
    assert!(o.server.token().is_none());
    assert!(o.daten.postfach_token.is_empty());
    drop(o);
    g.k.sperren().await;
    assert!(!g.k.ist_offen().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn automatische_sperre() {
    let s = Testserver::starten().await;
    let g = s.konto("cara").await;
    let k = g.k.clone();
    // 15 min default: background + foreground right away stays open.
    k.clone().hintergrund(20).await;
    assert!(!k.vordergrund().await);
    // Sofort: locks when going to the background.
    let mut e = k.einstellungen().await.unwrap();
    e.sperrzeit = Sperrzeit::Sofort;
    k.einstellungen_setzen(e).await.unwrap();
    k.clone().hintergrund(20).await;
    assert!(!k.ist_offen().await);
    assert!(k.vordergrund().await);
    // The setting survives unlocking.
    k.clone()
        .entsperren_mit_passphrase(PASSPHRASE.into())
        .await
        .unwrap();
    assert_eq!(
        k.einstellungen().await.unwrap().sperrzeit,
        Sperrzeit::Sofort
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn einladungen_und_konto_loeschen() {
    let s = Testserver::starten().await;
    let g = s.konto("dora").await;
    let k = g.k.clone();
    let e = k.einladung_erstellen().await.unwrap();
    let liste = k.einladungen().await.unwrap();
    assert_eq!(liste.einladungen.len(), 1);
    assert_eq!(liste.einladungen[0].code.as_deref(), e.code.as_deref());
    // The invite registers a second account.
    let h = s.geraet();
    h.k.clone()
        .registrieren("emil".into(), e.code.clone().unwrap(), PASSPHRASE.into())
        .await
        .unwrap();
    assert!(k.einladungen().await.unwrap().einladungen.is_empty());
    let e2 = k.einladung_erstellen().await.unwrap();
    k.einladung_zurueckziehen(e2.id).await.unwrap();
    assert!(k.einladungen().await.unwrap().einladungen.is_empty());

    k.geraet_einrichten().await.unwrap();
    k.konto_loeschen().await.unwrap();
    assert!(!k.ist_offen().await && !k.eingerichtet());
    assert!(g.plattform.schluessel.lock().unwrap().is_none());
    assert!(k.entsperrwege().unwrap().is_empty());
    // The name is free again.
    assert!(h.k.name_frei("dora".into(), s.einladung()).await.unwrap());
}
