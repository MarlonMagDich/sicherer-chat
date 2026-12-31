//! BA-19: real groups – create, message, add, remove, rename, admins, leave.
mod gemeinsam;

use std::sync::atomic::Ordering;

use gemeinsam::{Geraet, PASSPHRASE, Testserver};
use klient::melden::Meldegrund;
use klient::nachrichten::gruppenzeilen::Systemart;
use klient::relais::Stoerung;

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
    let mut mc = c.nachrichten(id.clone()).await.unwrap();
    mc.retain(|n| !n.system);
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

/// Texts of the chat after a sync; group lines in „[…]“.
async fn verlauf(g: &Geraet, gruppe: &str) -> Vec<String> {
    g.k.synchronisieren().await.unwrap();
    g.k.nachrichten(gruppe.to_owned())
        .await
        .unwrap()
        .into_iter()
        .map(|n| match n.systemart {
            Some(Systemart::Gruppe) => format!("[{}]", n.text),
            _ => n.text,
        })
        .collect()
}

async fn sende(g: &Geraet, gruppe: &str, text: &str) {
    g.k.senden(gruppe.to_owned(), text.into(), false)
        .await
        .unwrap();
}

async fn identitaet(g: &Geraet, gruppe: &str, name: &str) -> String {
    let g = g.k.gruppe(gruppe.to_owned()).await.unwrap();
    let m = g.mitglieder.into_iter().find(|m| m.name == name).unwrap();
    m.identitaet
}

async fn entferne(g: &Geraet, gruppe: &str, name: &str) {
    let id = identitaet(g, gruppe, name).await;
    g.k.gruppe_mitglied_entfernen(gruppe.to_owned(), id)
        .await
        .unwrap();
}

/// AE-29: every line from the view of the actor, the affected and a third member; lines are no
/// messages (not unread, no receipt, not reportable).
#[tokio::test(flavor = "multi_thread")]
async fn gruppenzeilen_aus_jeder_sicht() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let cara = s.konto("cara").await;
    let dora = s.konto("dora").await;
    let emil = s.konto("emil").await;
    let ab = kontakt(&anna, &bert).await;
    let ac = kontakt(&anna, &cara).await;
    let ad = kontakt(&anna, &dora).await;
    let ae = kontakt(&anna, &emil).await;
    let g = anna
        .k
        .gruppe_anlegen("Runde".into(), vec![ab, ac])
        .await
        .unwrap()
        .gruppe;
    let mut a = vec!["[Du hast bert und cara hinzugefügt]".to_owned()];
    let mut b = vec!["[anna hat dich hinzugefügt]".to_owned()];
    let mut c = b.clone();
    assert_eq!(verlauf(&anna, &g).await, a);
    assert_eq!(verlauf(&bert, &g).await, b);
    assert_eq!(verlauf(&cara, &g).await, c);

    // Several at once; the new ones see only their own joining.
    anna.k
        .gruppe_mitglieder_hinzufuegen(g.clone(), vec![ad, ae])
        .await
        .unwrap();
    // Renaming is no line.
    anna.k
        .gruppe_umbenennen(g.clone(), "Kreis".into())
        .await
        .unwrap();
    a.push("[Du hast dora und emil hinzugefügt]".into());
    b.push("[anna hat dora und emil hinzugefügt]".into());
    c.push("[anna hat dora und emil hinzugefügt]".into());
    let mut d = vec!["[anna hat dich hinzugefügt]".to_owned()];
    assert_eq!(verlauf(&anna, &g).await, a);
    assert_eq!(verlauf(&bert, &g).await, b);
    assert_eq!(verlauf(&cara, &g).await, c);
    assert_eq!(verlauf(&dora, &g).await, d);
    assert_eq!(verlauf(&emil, &g).await, d);

    entferne(&anna, &g, "cara").await;
    a.push("[Du hast cara entfernt]".into());
    b.push("[anna hat cara entfernt]".into());
    c.push("[anna hat dich entfernt]".into());
    d.push("[anna hat cara entfernt]".into());
    assert_eq!(verlauf(&anna, &g).await, a);
    assert_eq!(verlauf(&bert, &g).await, b);
    assert_eq!(verlauf(&cara, &g).await, c);

    // Dora leaves, Bert commits it: nobody reads that Bert did something.
    assert_eq!(verlauf(&dora, &g).await, d);
    dora.k.gruppe_verlassen(g.clone()).await.unwrap();
    a.push("[dora hat die Gruppe verlassen]".into());
    b.push("[dora hat die Gruppe verlassen]".into());
    d.push("[Du hast die Gruppe verlassen]".into());
    assert_eq!(verlauf(&bert, &g).await, b);
    assert_eq!(verlauf(&anna, &g).await, a);
    assert_eq!(verlauf(&dora, &g).await, d);

    // Not unread, no send state, not selectable in a report.
    let zeilen = bert.k.chats().await.unwrap();
    let zeile = zeilen.iter().find(|z| z.gruppe == g).unwrap();
    assert_eq!(zeile.ungelesen, 0);
    let ids: Vec<String> = bert
        .k
        .nachrichten(g.clone())
        .await
        .unwrap()
        .into_iter()
        .inspect(|n| assert!(n.system && n.sendestatus.is_none()))
        .map(|n| n.id)
        .collect();
    let f = bert
        .k
        .nachrichten_melden(g.clone(), ids, Meldegrund::Spam, String::new())
        .await
        .unwrap_err();
    assert_eq!(f.text(), "Wähle mindestens eine Nachricht aus.");

    // They expire like messages.
    bert.k.ansehen(g.clone()).await.unwrap();
    bert.k.uhr_vorstellen(25 * 3_600_000);
    assert!(bert.k.fegen_fuer_tests().await.unwrap() >= 4);
    assert!(bert.k.nachrichten(g).await.unwrap().is_empty());
}

/// Offline catch-up keeps the delivery order even with a wrong clock; fetching everything again
/// after a lost ack changes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn gruppenzeilen_reihenfolge_und_wiederholung() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let (cara, _, netz) = s.konto_beobachtet("cara").await;
    let dora = s.konto("dora").await;
    let ab = kontakt(&anna, &bert).await;
    let ac = kontakt(&anna, &cara).await;
    let ad = kontakt(&anna, &dora).await;
    let g = anna
        .k
        .gruppe_anlegen("Runde".into(), vec![ab, ac])
        .await
        .unwrap()
        .gruppe;
    bert.k.synchronisieren().await.unwrap();
    cara.k.synchronisieren().await.unwrap();

    netz.offline.store(true, Ordering::SeqCst);
    cara.k.relais_trennen_fuer_tests().await;
    sende(&anna, &g, "eins").await;
    anna.k
        .gruppe_mitglieder_hinzufuegen(g.clone(), vec![ad])
        .await
        .unwrap();
    sende(&anna, &g, "zwei").await;
    entferne(&anna, &g, "dora").await;
    bert.k.synchronisieren().await.unwrap();
    sende(&bert, &g, "drei").await;

    netz.offline.store(false, Ordering::SeqCst);
    cara.k.uhr_vorstellen(3_600_000);
    let soll = [
        "[anna hat dich hinzugefügt]",
        "eins",
        "[anna hat dora hinzugefügt]",
        "zwei",
        "[anna hat dora entfernt]",
        "drei",
    ];
    assert_eq!(verlauf(&cara, &g).await, soll);
    assert_eq!(
        verlauf(&anna, &g).await,
        [
            "[Du hast bert und cara hinzugefügt]",
            "eins",
            "[Du hast dora hinzugefügt]",
            "zwei",
            "[Du hast dora entfernt]",
            "drei",
        ]
    );

    // Lost ack: the server hands out what it still has once more.
    for x in [&anna, &cara] {
        let vorher = verlauf(x, &g).await;
        s.z.db().execute("DELETE FROM lesemarken", []).unwrap();
        assert_eq!(verlauf(x, &g).await, vorher);
        assert_eq!(verlauf(x, &g).await, vorher);
    }
}

/// Catch-up over senders whose clocks disagree: every line stays between the messages delivered
/// before and after it, also when the earlier message carries the later time.
#[tokio::test(flavor = "multi_thread")]
async fn gruppenzeilen_bei_verstellten_uhren() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let (cara, _, netz) = s.konto_beobachtet("cara").await;
    let dora = s.konto("dora").await;
    let ab = kontakt(&anna, &bert).await;
    let ac = kontakt(&anna, &cara).await;
    let ad = kontakt(&anna, &dora).await;
    let g = anna
        .k
        .gruppe_anlegen("Runde".into(), vec![ab, ac])
        .await
        .unwrap()
        .gruppe;
    bert.k.synchronisieren().await.unwrap();
    cara.k.synchronisieren().await.unwrap();

    netz.offline.store(true, Ordering::SeqCst);
    cara.k.relais_trennen_fuer_tests().await;
    // Anna's clock is ten minutes ahead of Bert's.
    anna.k.uhr_vorstellen(600_000);
    sende(&anna, &g, "eins").await;
    anna.k
        .gruppe_mitglieder_hinzufuegen(g.clone(), vec![ad])
        .await
        .unwrap();
    bert.k.synchronisieren().await.unwrap();
    sende(&bert, &g, "zwei").await;
    entferne(&anna, &g, "dora").await;
    bert.k.synchronisieren().await.unwrap();
    sende(&bert, &g, "drei").await;

    netz.offline.store(false, Ordering::SeqCst);
    let soll = [
        "[anna hat dich hinzugefügt]",
        "eins",
        "[anna hat dora hinzugefügt]",
        "zwei",
        "[anna hat dora entfernt]",
        "drei",
    ];
    assert_eq!(verlauf(&cara, &g).await, soll);
    assert_eq!(verlauf(&bert, &g).await, soll);
    // An own message written now comes last and stays there once it is read back.
    sende(&cara, &g, "vier").await;
    for _ in 0..2 {
        assert_eq!(verlauf(&cara, &g).await.last().unwrap(), "vier");
    }
    assert_eq!(verlauf(&bert, &g).await.last().unwrap(), "vier");
}

/// Own messages queued offline before the commit is fetched, but delivered after it: they go
/// behind the line, in their order, also when an earlier message carries a later time.
#[tokio::test(flavor = "multi_thread")]
async fn gruppenzeile_vor_eigenen_wartenden() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let (cara, _, netz) = s.konto_beobachtet("cara").await;
    let dora = s.konto("dora").await;
    let ab = kontakt(&anna, &bert).await;
    let ac = kontakt(&anna, &cara).await;
    let ad = kontakt(&anna, &dora).await;
    let g = anna
        .k
        .gruppe_anlegen("Runde".into(), vec![ab, ac])
        .await
        .unwrap()
        .gruppe;
    bert.k.synchronisieren().await.unwrap();
    cara.k.synchronisieren().await.unwrap();
    anna.k.uhr_vorstellen(600_000);
    sende(&anna, &g, "eins").await;
    assert_eq!(verlauf(&cara, &g).await.last().unwrap(), "eins");

    netz.offline.store(true, Ordering::SeqCst);
    cara.k.relais_trennen_fuer_tests().await;
    for text in ["zwei", "drei"] {
        // Offline: stays queued whether or not the call reports it.
        let _ = cara.k.senden(g.clone(), text.into(), false).await;
    }
    let wartend = cara.k.nachrichten(g.clone()).await.unwrap();
    assert_eq!(wartend.len(), 4, "both are queued and shown");
    anna.k
        .gruppe_mitglieder_hinzufuegen(g.clone(), vec![ad])
        .await
        .unwrap();
    netz.offline.store(false, Ordering::SeqCst);

    let soll = [
        "[anna hat dich hinzugefügt]",
        "eins",
        "[anna hat dora hinzugefügt]",
        "zwei",
        "drei",
    ];
    // The connection may still be on its way back.
    let mut verbunden = false;
    for _ in 0..100 {
        verbunden = cara.k.synchronisieren().await.is_ok();
        if verbunden {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(verbunden, "never online again");
    // Delivered with the first sync, read back with the next one at the latest.
    cara.k.synchronisieren().await.unwrap();
    for _ in 0..3 {
        assert_eq!(verlauf(&cara, &g).await, soll);
    }
    assert_eq!(verlauf(&bert, &g).await, soll);
}

/// The server took the commit, its answer got lost: the line comes once, with the next fetch.
#[tokio::test(flavor = "multi_thread")]
async fn gruppenzeile_nach_verlorener_antwort() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let cara = s.konto("cara").await;
    let ab = kontakt(&anna, &bert).await;
    let ac = kontakt(&anna, &cara).await;
    let g = anna
        .k
        .gruppe_anlegen("Runde".into(), vec![ab])
        .await
        .unwrap()
        .gruppe;
    verlauf(&bert, &g).await;
    anna.k.synchronisieren().await.unwrap();
    anna.k.einwerfen_stoeren(Stoerung::AntwortVerloren);
    let r = anna
        .k
        .gruppe_mitglieder_hinzufuegen(g.clone(), vec![ac])
        .await;
    assert!(r.is_err());
    anna.k.einwerfen_stoeren(Stoerung::Keine);
    let soll = ["[Du hast bert hinzugefügt]", "[Du hast cara hinzugefügt]"];
    assert_eq!(verlauf(&anna, &g).await, soll);
    assert_eq!(verlauf(&anna, &g).await, soll);
    assert_eq!(
        verlauf(&bert, &g).await,
        ["[anna hat dich hinzugefügt]", "[anna hat cara hinzugefügt]"]
    );
    assert_eq!(verlauf(&cara, &g).await, ["[anna hat dich hinzugefügt]"]);
}

/// Two devices per account: the own other device reads „Du hast …“; pairing a device or an
/// update is no line for anyone.
#[tokio::test(flavor = "multi_thread")]
async fn gruppenzeilen_zwei_geraete() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let cara = s.konto("cara").await;
    let ab = kontakt(&anna, &bert).await;
    let ac = kontakt(&anna, &cara).await;
    let g = anna
        .k
        .gruppe_anlegen("Runde".into(), vec![ab.clone()])
        .await
        .unwrap()
        .gruppe;
    verlauf(&bert, &g).await;
    let anna2 = s.koppeln(&anna.k).await;
    let bert2 = s.koppeln(&bert.k).await;
    for x in [&anna, &bert, &anna2, &bert2, &anna, &bert] {
        x.k.synchronisieren().await.unwrap();
    }
    assert_eq!(
        verlauf(&anna, &g).await,
        ["[Du hast bert hinzugefügt]"],
        "paired devices are no members"
    );
    assert_eq!(verlauf(&bert, &g).await, ["[anna hat dich hinzugefügt]"]);
    let leer: [&str; 0] = [];
    assert_eq!(verlauf(&anna2, &g).await, leer);
    assert_eq!(verlauf(&bert2, &g).await, leer);

    anna.k
        .gruppe_mitglieder_hinzufuegen(g.clone(), vec![ac])
        .await
        .unwrap();
    assert_eq!(verlauf(&anna2, &g).await, ["[Du hast cara hinzugefügt]"]);
    assert_eq!(verlauf(&bert2, &g).await, ["[anna hat cara hinzugefügt]"]);

    // A group created on one own device: no „hat dich hinzugefügt“ on the other one.
    let neu = anna
        .k
        .gruppe_anlegen("Neu".into(), vec![ab])
        .await
        .unwrap()
        .gruppe;
    assert_eq!(verlauf(&anna2, &neu).await, leer);
    assert_eq!(verlauf(&bert2, &neu).await, ["[anna hat dich hinzugefügt]"]);
}

/// Lets the app of `g` die at write `noch` + 1 of its chat `gruppe`.
async fn absturz(g: &Geraet, gruppe: &str, noch: u32) {
    let o = g.k.offen_fuer_tests().await;
    o.tresor.absturz_vor(&format!("chat:{gruppe}"), noch);
}

/// Starts the app again: everything held in memory is gone, only the store counts.
async fn neustart(g: &Geraet) {
    g.k.sperren().await;
    g.k.clone()
        .entsperren_mit_passphrase(PASSPHRASE.into())
        .await
        .unwrap();
}

/// The app dies while a group change is being stored: afterwards every line is there exactly
/// once – foreign commit, own commit (at each of its writes) and Welcome.
#[tokio::test(flavor = "multi_thread")]
async fn gruppenzeilen_nach_absturz() {
    gruppenzeilen_nach_fehler(Fehler::Absturz).await;
}

/// The same with a write that fails while the app stays open: core and chat in memory go back
/// to the stored state, the retry without a restart brings every line exactly once.
#[tokio::test(flavor = "multi_thread")]
async fn gruppenzeilen_nach_schreibfehler() {
    gruppenzeilen_nach_fehler(Fehler::Schreiben).await;
}

/// The same if the rollback cannot read the store either: nothing is written until the stored
/// state is back.
#[tokio::test(flavor = "multi_thread")]
async fn gruppenzeilen_nach_schreib_und_lesefehler() {
    gruppenzeilen_nach_fehler(Fehler::SchreibenUndLesen).await;
}

#[derive(Clone, Copy, PartialEq)]
enum Fehler {
    /// The app dies at the write and starts again.
    Absturz,
    /// Writes fail for a while, the app stays open.
    Schreiben,
    /// One write fails, then every read for a while; the app stays open.
    SchreibenUndLesen,
}

/// [`absturz`], for [`Fehler::SchreibenUndLesen`] with the reads failing afterwards.
async fn fehler_setzen(g: &Geraet, gruppe: &str, noch: u32, fehler: Fehler) {
    absturz(g, gruppe, noch).await;
    if fehler == Fehler::SchreibenUndLesen {
        let o = g.k.offen_fuer_tests().await;
        o.tresor.lesefehler_nach_absturz();
    }
}

/// Ends the fault set by [`absturz`], by a restart or with the app staying open; returns
/// whether the intended write was reached and failed.
async fn fehler_beenden(g: &Geraet, fehler: Fehler) -> bool {
    let eingetreten = {
        let o = g.k.offen_fuer_tests().await;
        let e = o.tresor.absturz_eingetreten();
        if fehler != Fehler::Absturz {
            o.tresor.absturz_vorbei();
        }
        e
    };
    match fehler {
        Fehler::Absturz => neustart(g).await,
        Fehler::Schreiben => {}
        // An unrelated account save comes first: it must not keep the advanced core.
        Fehler::SchreibenUndLesen => {
            let e = g.k.einstellungen().await.unwrap();
            g.k.einstellungen_setzen(e).await.unwrap();
        }
    }
    eingetreten
}

async fn gruppenzeilen_nach_fehler(fehler: Fehler) {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let dora = s.konto("dora").await;
    let ab = kontakt(&anna, &bert).await;
    let ad = kontakt(&anna, &dora).await;
    let g = anna
        .k
        .gruppe_anlegen("Runde".into(), vec![ab])
        .await
        .unwrap()
        .gruppe;
    // Welcome: the chat of the group does not exist before.
    fehler_setzen(&bert, &g, 0, fehler).await;
    let _ = bert.k.synchronisieren().await;
    assert!(fehler_beenden(&bert, fehler).await, "fault fired");
    let mut soll = vec!["[anna hat dich hinzugefügt]".to_owned()];
    assert_eq!(verlauf(&bert, &g).await, soll);

    // Foreign commit.
    anna.k
        .gruppe_mitglieder_hinzufuegen(g.clone(), vec![ad.clone()])
        .await
        .unwrap();
    fehler_setzen(&bert, &g, 0, fehler).await;
    let _ = bert.k.synchronisieren().await;
    assert!(fehler_beenden(&bert, fehler).await, "fault fired");
    soll.push("[anna hat dora hinzugefügt]".into());
    assert_eq!(verlauf(&bert, &g).await, soll);
    assert_eq!(verlauf(&bert, &g).await, soll);
    entferne(&anna, &g, "dora").await;
    soll.push("[anna hat dora entfernt]".into());

    // Own commit: whatever the server took has its line, the rest never happened.
    // Every write of the change fails once, until an attempt needs no further write.
    let mut angekommen = 0;
    let mut noch = 0;
    loop {
        fehler_setzen(&anna, &g, noch, fehler).await;
        let _ = anna
            .k
            .gruppe_mitglieder_hinzufuegen(g.clone(), vec![ad.clone()])
            .await;
        let eingetreten = fehler_beenden(&anna, fehler).await;
        anna.k.synchronisieren().await.unwrap();
        let da = anna.k.gruppe(g.clone()).await.unwrap().mitglieder;
        if da.iter().any(|m| m.name == "dora") {
            angekommen += u32::from(eingetreten);
            soll.push("[anna hat dora hinzugefügt]".into());
            entferne(&anna, &g, "dora").await;
            soll.push("[anna hat dora entfernt]".into());
        }
        assert_eq!(verlauf(&bert, &g).await, soll, "write {noch}");
        let eigene: Vec<String> = soll[1..]
            .iter()
            .map(|t| t.replace("anna hat", "Du hast"))
            .collect();
        assert_eq!(verlauf(&anna, &g).await[1..], eigene, "write {noch}");
        if !eingetreten {
            break;
        }
        noch += 1;
        assert!(noch < 30, "the change never ran without the fault");
    }
    assert!(angekommen >= 2, "faults after the server took the commit");
}

/// A message with the exact text of a group line stays a message of its sender.
#[tokio::test(flavor = "multi_thread")]
async fn hinweistext_bleibt_nachricht() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let ab = kontakt(&anna, &bert).await;
    let g = anna
        .k
        .gruppe_anlegen("Runde".into(), vec![ab])
        .await
        .unwrap()
        .gruppe;
    verlauf(&bert, &g).await;
    let texte = [
        "anna hat dich hinzugefügt",
        "anna hat dora hinzugefügt",
        "dora hat die Gruppe verlassen",
        "anna hat dora entfernt",
    ];
    for t in texte {
        sende(&anna, &g, t).await;
    }
    let soll = [&["[anna hat dich hinzugefügt]"][..], &texte[..]].concat();
    assert_eq!(verlauf(&bert, &g).await, soll);
    let n = bert.k.nachrichten(g.clone()).await.unwrap();
    for (n, t) in n[1..].iter().zip(texte) {
        assert_eq!(n.text, t);
        assert!(!n.system && n.systemart.is_none() && !n.eigen);
        assert_eq!(n.absender.as_deref(), Some("anna"));
    }
}
