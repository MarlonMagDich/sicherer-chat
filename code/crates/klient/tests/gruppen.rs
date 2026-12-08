//! BA-19: real groups – create, message, add, remove, rename, admins, leave.
mod gemeinsam;

use gemeinsam::{Geraet, Testserver};

/// `a` and `b` become contacts (QR); returns the 1:1 chat id.
async fn kontakt(a: &Geraet, b: &Geraet) -> String {
    let qr = a.k.eigener_kontakt_qr().await.unwrap();
    let k = b.k.kontakt_qr_scannen(qr, false).await.unwrap();
    a.k.eingang_abholen().await.unwrap();
    k.gruppe
}

#[tokio::test(flavor = "multi_thread")]
async fn gruppe_lebenszyklus() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let cara = s.konto("cara").await;
    let dora = s.konto("dora").await;
    let (a, b, c, d) = (
        anna.k.clone(),
        bert.k.clone(),
        cara.k.clone(),
        dora.k.clone(),
    );
    let ab = kontakt(&anna, &bert).await;
    let ac = kontakt(&anna, &cara).await;
    kontakt(&anna, &dora).await;

    let f = a
        .gruppe_anlegen(" ".into(), vec![ab.clone()])
        .await
        .unwrap_err();
    assert_eq!(f.text(), "Bitte gib einen Gruppennamen ein.");
    let f = a.gruppe_anlegen("X".into(), vec![]).await.unwrap_err();
    assert_eq!(f.text(), "Wähle mindestens einen Kontakt aus.");

    let g = a
        .gruppe_anlegen("  Familie   Test ".into(), vec![ab.clone(), ac.clone()])
        .await
        .unwrap();
    assert_eq!(g.name, "Familie Test");
    assert!(g.admin);
    assert_eq!(g.mitglieder.len(), 3);
    let id = g.gruppe.clone();

    // Welcome from an admin who is a contact: joined on sync.
    b.synchronisieren().await.unwrap();
    c.synchronisieren().await.unwrap();
    let gb = b.gruppen().await.unwrap();
    assert_eq!(gb.len(), 1);
    assert_eq!((gb[0].name.as_str(), gb[0].admin), ("Familie Test", false));
    // Bert does not know Cara: shown as „Gruppenmitglied“.
    let m = gb[0].mitglieder.iter().find(|m| m.name == "cara").unwrap();
    assert_eq!(m.marke, "Gruppenmitglied");
    let m = gb[0].mitglieder.iter().find(|m| m.name == "anna").unwrap();
    assert_eq!(m.marke, "Kontakt · verifiziert");

    a.senden(id.clone(), "Hallo alle".into(), false)
        .await
        .unwrap();
    b.senden(id.clone(), "Hallo von Bert".into(), false)
        .await
        .unwrap();
    c.synchronisieren().await.unwrap();
    let mc = c.nachrichten(id.clone()).await.unwrap();
    assert_eq!(mc.len(), 2);
    let von_anna = mc.iter().find(|n| n.text == "Hallo alle").unwrap();
    assert_eq!(
        (
            von_anna.absender.as_deref(),
            von_anna.absender_marke.as_str()
        ),
        (Some("anna"), "")
    );
    let von_bert = mc.iter().find(|n| n.text == "Hallo von Bert").unwrap();
    assert_eq!(von_bert.absender_marke, "Gruppenmitglied");

    // Only admins change the group.
    let f = b
        .gruppe_umbenennen(id.clone(), "Neu".into())
        .await
        .unwrap_err();
    assert_eq!(f.text(), "Nur Admins können das ändern.");
    a.gruppe_umbenennen(id.clone(), "Familie".into())
        .await
        .unwrap();
    b.synchronisieren().await.unwrap();
    assert_eq!(b.gruppe(id.clone()).await.unwrap().name, "Familie");

    // Add Dora; remove Cara (her chat ends, she cannot read new messages).
    a.gruppe_mitglieder_hinzufuegen(id.clone(), vec![ab.clone()])
        .await
        .unwrap_err();
    let ad = a
        .kontakte()
        .await
        .unwrap()
        .into_iter()
        .find(|k| k.name == "dora")
        .unwrap()
        .gruppe;
    a.gruppe_mitglieder_hinzufuegen(id.clone(), vec![ad])
        .await
        .unwrap();
    d.synchronisieren().await.unwrap();
    assert_eq!(d.gruppen().await.unwrap().len(), 1);
    let cara_id = g
        .mitglieder
        .iter()
        .find(|m| m.name == "cara")
        .unwrap()
        .identitaet
        .clone();
    a.gruppe_mitglied_entfernen(id.clone(), cara_id)
        .await
        .unwrap();
    a.senden(id.clone(), "Ohne Cara".into(), false)
        .await
        .unwrap();
    c.synchronisieren().await.unwrap();
    let zc = c.chats().await.unwrap();
    let zeile = zc.iter().find(|z| z.gruppe == id).unwrap();
    assert!(zeile.beendet);
    assert!(
        !c.nachrichten(id.clone())
            .await
            .unwrap()
            .iter()
            .any(|n| n.text == "Ohne Cara")
    );
    d.synchronisieren().await.unwrap();
    assert!(
        d.nachrichten(id.clone())
            .await
            .unwrap()
            .iter()
            .any(|n| n.text == "Ohne Cara")
    );

    // Admins: the last admin must appoint another one before leaving.
    let f = a.gruppe_verlassen(id.clone()).await.unwrap_err();
    assert_eq!(f.text(), "Ernenne zuerst ein anderes Mitglied zum Admin.");
    let bert_id = g
        .mitglieder
        .iter()
        .find(|m| m.name == "bert")
        .unwrap()
        .identitaet
        .clone();
    a.gruppe_admin_setzen(id.clone(), bert_id, true)
        .await
        .unwrap();
    a.gruppe_verlassen(id.clone()).await.unwrap();
    assert!(a.gruppe(id.clone()).await.unwrap().verlassen);
    // Another member commits the leave proposals on its next fetch.
    b.synchronisieren().await.unwrap();
    a.synchronisieren().await.unwrap();
    assert!(
        a.chats()
            .await
            .unwrap()
            .iter()
            .find(|z| z.gruppe == id)
            .unwrap()
            .beendet
    );
    let gb = b.gruppe(id.clone()).await.unwrap();
    assert!(gb.admin);
    assert!(!gb.mitglieder.iter().any(|m| m.name == "anna"));
    a.gruppe_entfernen(id.clone()).await.unwrap();
    assert!(a.gruppen().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn fremde_gruppe_wird_verworfen() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let cara = s.konto("cara").await;
    let ab = kontakt(&anna, &bert).await;
    kontakt(&bert, &cara).await;
    // Bert adds Cara, who does not know Anna: still fine (Bert is admin and her contact)…
    let bc = bert
        .k
        .kontakte()
        .await
        .unwrap()
        .into_iter()
        .find(|k| k.name == "cara")
        .unwrap()
        .gruppe;
    let ba = bert
        .k
        .kontakte()
        .await
        .unwrap()
        .into_iter()
        .find(|k| k.name == "anna")
        .unwrap()
        .gruppe;
    bert.k
        .gruppe_anlegen("B".into(), vec![ba, bc])
        .await
        .unwrap();
    cara.k.synchronisieren().await.unwrap();
    assert_eq!(cara.k.gruppen().await.unwrap().len(), 1);
    // …but a group from someone who is no contact is dropped (PA-04): Cara deletes Anna, Anna
    // still lists Cara and invites her.
    let ac = kontakt(&cara, &anna).await;
    let ca = cara
        .k
        .kontakte()
        .await
        .unwrap()
        .into_iter()
        .find(|k| k.name == "anna")
        .unwrap();
    cara.k.kontakt_loeschen(ca.gruppe).await.unwrap();
    let _ = ab;
    anna.k
        .gruppe_anlegen("Fremd".into(), vec![ac])
        .await
        .unwrap();
    cara.k.synchronisieren().await.unwrap();
    let namen: Vec<String> = cara
        .k
        .gruppen()
        .await
        .unwrap()
        .into_iter()
        .map(|g| g.name)
        .collect();
    assert_eq!(namen, vec!["B".to_owned()]);
}
