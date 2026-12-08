//! BA-21: attestation at registration and pairing, device confirmation levels, notice when a
//! contact adds a device.

mod gemeinsam;

use gemeinsam::Testserver;

async fn kontakt(a: &gemeinsam::Geraet, b: &gemeinsam::Geraet) -> String {
    let qr = a.k.eigener_kontakt_qr().await.unwrap();
    let k = b.k.kontakt_qr_scannen(qr, false).await.unwrap();
    a.k.eingang_abholen().await.unwrap();
    k.gruppe
}

#[tokio::test(flavor = "multi_thread")]
async fn kontakt_sieht_neues_geraet() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let chat = kontakt(&anna, &bert).await;
    let a = anna.k.clone();
    a.synchronisieren().await.unwrap();
    let k = a.kontakte().await.unwrap();
    assert!(!k.iter().find(|k| k.gruppe == chat).unwrap().neues_geraet);

    let _bert2 = s.koppeln(&bert.k).await;
    a.synchronisieren().await.unwrap();
    let k = a.kontakte().await.unwrap();
    let k = k.iter().find(|k| k.gruppe == chat).unwrap();
    assert!(k.neues_geraet, "{k:?}");
    assert_eq!(k.geraete, 2);
    assert!(!k.pausiert);
    let k = a.neues_geraet_gesehen(chat.clone()).await.unwrap();
    assert!(!k.neues_geraet);
}

#[tokio::test(flavor = "multi_thread")]
async fn nur_attestierte_app_und_geraetestufe() {
    let geheim = server::zufall::<64>();
    let s = Testserver::starten_mit(gemeinsam::mit_attestierung(geheim)).await;
    // A client without attestation can neither register …
    let ohne = s.geraet_ohne_attestierung();
    let f = ohne
        .k
        .clone()
        .registrieren(
            "mallory".into(),
            s.einladung(),
            gemeinsam::PASSPHRASE.into(),
        )
        .await
        .unwrap_err();
    assert_eq!(f.code(), Some("attestierung_fehlt"));
    assert!(f.text().contains("echte App"));
    assert!(!ohne.k.eingerichtet());

    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    // … nor pair.
    let ohne = s.geraet_ohne_attestierung();
    let qr = ohne.k.kopplung_starten().unwrap();
    let alt = tokio::spawn({
        let a = anna.k.clone();
        async move { a.geraet_koppeln(qr).await }
    });
    assert!(ohne.k.kopplung_abwarten().await.unwrap());
    let f = ohne
        .k
        .clone()
        .kopplung_abschliessen(gemeinsam::PASSPHRASE.into())
        .await
        .unwrap_err();
    assert_eq!(f.code(), Some("attestierung_fehlt"));
    alt.abort();
    assert_eq!(anna.k.geraete().await.unwrap().len(), 1);

    // Contacts see „App (geprüft)“ – checked against the server key, not the pinned one here.
    kontakt(&anna, &bert).await;
    bert.k.synchronisieren().await.unwrap();
    let o = kern::release::oeffentlich(&geheim).unwrap();
    bert.k.geraeteschluessel_fuer_tests(o);
    assert_eq!(
        bert.k.kontakt_geraetestufe("anna".into()).await.unwrap(),
        klient::geraete::Geraetestufe::App
    );
    // Under the pinned production key the test server's confirmation does not count.
    let cara = s.konto("cara").await;
    kontakt(&anna, &cara).await;
    assert_eq!(
        cara.k.kontakt_geraetestufe("anna".into()).await.unwrap(),
        klient::geraete::Geraetestufe::Warnung
    );

    // BA-22: group members who are no contacts get their level via their identity.
    let von_anna = anna.k.kontakte().await.unwrap();
    let ids: Vec<String> = von_anna.iter().map(|k| k.gruppe.clone()).collect();
    let g = anna.k.gruppe_anlegen("Runde".into(), ids).await.unwrap();
    bert.k.synchronisieren().await.unwrap();
    let g = bert.k.gruppe(g.gruppe).await.unwrap();
    let c = g.mitglieder.iter().find(|m| m.name == "cara").unwrap();
    assert!(bert.k.kontakt_geraetestufe("cara".into()).await.is_err());
    assert_eq!(
        bert.k
            .mitglied_geraetestufe("cara".into(), c.identitaet.clone())
            .await
            .unwrap(),
        klient::geraete::Geraetestufe::App
    );
    // A wrong name/identity pair counts no device as „App“.
    let a = g.mitglieder.iter().find(|m| m.name == "anna").unwrap();
    assert_eq!(
        bert.k
            .mitglied_geraetestufe("cara".into(), a.identitaet.clone())
            .await
            .unwrap(),
        klient::geraete::Geraetestufe::Warnung
    );
}

/// D-30 (BA-23/T07): only the operator's App Review invite lets one device in without
/// attestation; it is shown as „Gerät mit Warnung“ and the invite is used up.
#[tokio::test(flavor = "multi_thread")]
async fn pruefkontakt_ohne_attestierung() {
    let geheim = server::zufall::<64>();
    let s = Testserver::starten_mit(gemeinsam::mit_attestierung(geheim)).await;
    let code = server::einladungen::pruefkontakt_einladung_anlegen(&s.z.db(), s.z.jetzt()).unwrap();
    let bot = s.geraet_ohne_attestierung();
    bot.k
        .clone()
        .registrieren(
            "pruefkontakt".into(),
            code.clone(),
            gemeinsam::PASSPHRASE.into(),
        )
        .await
        .unwrap();
    bot.schluessel_abwarten().await;

    // Single use: a second unattested client cannot reuse it …
    let zweiter = s.geraet_ohne_attestierung();
    assert!(
        zweiter
            .k
            .clone()
            .registrieren("mallory".into(), code, gemeinsam::PASSPHRASE.into())
            .await
            .is_err()
    );
    assert!(!zweiter.k.eingerichtet());
    // … and a normal invite still needs attestation.
    let f = zweiter
        .k
        .clone()
        .registrieren(
            "mallory".into(),
            s.einladung(),
            gemeinsam::PASSPHRASE.into(),
        )
        .await
        .unwrap_err();
    assert_eq!(f.code(), Some("attestierung_fehlt"));

    let anna = s.konto("anna").await;
    kontakt(&bot, &anna).await;
    assert_eq!(
        anna.k
            .kontakt_geraetestufe("pruefkontakt".into())
            .await
            .unwrap(),
        klient::geraete::Geraetestufe::Warnung
    );
}
