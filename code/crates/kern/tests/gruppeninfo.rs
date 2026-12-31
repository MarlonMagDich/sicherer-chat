//! Real groups: name, admin roles, commit policy, leave by proposal (BA-08 T02).

use kern::gruppe::{Eingang, Gruppe, Kontoangabe, Kontowechsel};
use kern::gruppeninfo::{Gruppeninfo, konto_hash};
use kern::identitaet::{Geraet, Konto};
use kern::{Anbieter, schluesselpakete};
use tls_codec::Serialize as _;

struct T {
    a: Anbieter,
    g: Geraet,
}

fn t(name: &str) -> T {
    T {
        a: Anbieter::neu().unwrap(),
        g: Geraet::neu(&Konto::neu(name).unwrap()).unwrap(),
    }
}

fn paket(t: &T) -> Vec<u8> {
    schluesselpakete::erzeugen(&t.a, &t.g, 1).unwrap().remove(0)
}

fn hash(t: &T) -> [u8; 32] {
    konto_hash(&t.a, &t.g.nachweis().inhalt.konto).unwrap()
}

#[test]
fn info_kodierung() {
    let i = Gruppeninfo {
        name: "Wandergruppe 🥾".into(),
        admins: vec![[7; 32], [9; 32]],
    };
    assert_eq!(Gruppeninfo::lesen(&i.kodieren().unwrap()).unwrap(), i);
    let leer = Gruppeninfo {
        name: " ".into(),
        admins: vec![[1; 32]],
    };
    assert!(leer.kodieren().is_err());
    let ohne_admin = Gruppeninfo {
        name: "x".into(),
        admins: vec![],
    };
    assert!(ohne_admin.kodieren().is_err());
}

#[test]
fn admins_austritt_umbenennen() {
    let (alice, bob, carol, dave) = (t("alice"), t("bob"), t("carol"), t("dave"));
    let info = Gruppeninfo {
        name: "Team".into(),
        admins: vec![hash(&alice)],
    };
    let mut ga = Gruppe::erstellen_mit_info(&alice.a, &alice.g, &info).unwrap();
    assert!(ga.bin_admin(&alice.a).unwrap());
    let aus = ga
        .hinzufuegen(&alice.a, &alice.g, &[&paket(&bob), &paket(&carol)])
        .unwrap();
    ga.bestaetigt(&alice.a).unwrap();
    let w = aus.welcome.unwrap();
    let mut gb = Gruppe::beitreten(&bob.a, &w).unwrap();
    let mut gc = Gruppe::beitreten(&carol.a, &w).unwrap();
    assert_eq!(gb.info().unwrap().unwrap().name, "Team");
    assert!(!gb.bin_admin(&bob.a).unwrap());

    // Non-admins can neither add others nor rename; nothing stays pending.
    assert!(gb.hinzufuegen(&bob.a, &bob.g, &[&paket(&dave)]).is_err());
    assert!(!gb.hat_offenen_commit());
    let umbenannt = Gruppeninfo {
        name: "Neu".into(),
        admins: vec![hash(&bob)],
    };
    assert!(gb.info_setzen(&bob.a, &bob.g, &umbenannt).is_err());
    let carol_idx = gc.eigener_index();
    assert!(gb.entfernen(&bob.a, &bob.g, &[carol_idx]).is_err());

    // The admin renames and makes Bob admin too.
    let neu = Gruppeninfo {
        name: "Team Süd".into(),
        admins: vec![hash(&alice), hash(&bob)],
    };
    let r = ga.info_setzen(&alice.a, &alice.g, &neu).unwrap();
    ga.bestaetigt(&alice.a).unwrap();
    gb.verarbeiten(&bob.a, &r.commit, true).unwrap();
    gc.verarbeiten(&carol.a, &r.commit, true).unwrap();
    assert_eq!(gc.info().unwrap().unwrap(), neu);
    assert!(gb.bin_admin(&bob.a).unwrap());

    // Bob may add now.
    let d = gb.hinzufuegen(&bob.a, &bob.g, &[&paket(&dave)]).unwrap();
    gb.bestaetigt(&bob.a).unwrap();
    ga.verarbeiten(&alice.a, &d.commit, true).unwrap();
    gc.verarbeiten(&carol.a, &d.commit, true).unwrap();
    let mut gd = Gruppe::beitreten(&dave.a, &d.welcome.unwrap()).unwrap();

    // Carol leaves: her Remove proposal, committed by Dave (not an admin).
    let vorschlaege = gc.verlassen(&carol.a, &carol.g).unwrap();
    assert_eq!(vorschlaege.len(), 1);
    for p in &vorschlaege {
        for (g, x) in [(&mut ga, &alice), (&mut gb, &bob), (&mut gd, &dave)] {
            assert_eq!(g.verarbeiten(&x.a, p, false).unwrap(), Eingang::Vorschlag);
        }
    }
    let c = gd
        .vorschlaege_festschreiben(&dave.a, &dave.g)
        .unwrap()
        .unwrap();
    gd.bestaetigt(&dave.a).unwrap();
    ga.verarbeiten(&alice.a, &c.commit, true).unwrap();
    gb.verarbeiten(&bob.a, &c.commit, true).unwrap();
    assert!(matches!(
        gc.verarbeiten(&carol.a, &c.commit, true).unwrap(),
        Eingang::Commit { epoche, entfernt: true, .. } if epoche == ga.epoche()
    ));
    assert_eq!(ga.mitglieder().unwrap().len(), 3);
    // Nothing left to commit.
    assert!(
        ga.vorschlaege_festschreiben(&alice.a, &alice.g)
            .unwrap()
            .is_none()
    );
}

#[test]
fn entfernte_schreiben_nicht_in_alter_epoche() {
    use kern::nachricht::{Empfangen, empfangen, senden};
    let (alice, bob, carol) = (t("alice"), t("bob"), t("carol"));
    let info = Gruppeninfo {
        name: "Drei".into(),
        admins: vec![hash(&alice)],
    };
    let mut ga = Gruppe::erstellen_mit_info(&alice.a, &alice.g, &info).unwrap();
    let aus = ga
        .hinzufuegen(&alice.a, &alice.g, &[&paket(&bob), &paket(&carol)])
        .unwrap();
    ga.bestaetigt(&alice.a).unwrap();
    let w = aus.welcome.unwrap();
    let mut gb = Gruppe::beitreten(&bob.a, &w).unwrap();
    let mut gc = Gruppe::beitreten(&carol.a, &w).unwrap();

    // Both write in epoch 1; then Alice removes Bob (epoch 2).
    let von_bob = senden(&mut gb, &bob.a, &bob.g, b"noch da").unwrap();
    let von_alice = senden(&mut ga, &alice.a, &alice.g, b"auch da").unwrap();
    let r = ga
        .entfernen(&alice.a, &alice.g, &[gb.eigener_index()])
        .unwrap();
    ga.bestaetigt(&alice.a).unwrap();
    gc.verarbeiten(&carol.a, &r.commit, true).unwrap();

    // Late delivery: Alice (still a member) is accepted, Bob (removed) is not.
    assert!(matches!(
        empfangen(&mut gc, &carol.a, &von_alice, false).unwrap(),
        Empfangen::Nachricht { .. }
    ));
    assert!(empfangen(&mut gc, &carol.a, &von_bob, false).is_err());
    // Bob cannot read the next epoch.
    let neu = senden(&mut gc, &carol.a, &carol.g, b"ohne Bob").unwrap();
    assert!(gb.verarbeiten(&bob.a, &r.commit, true).is_ok());
    assert!(empfangen(&mut gb, &bob.a, &neu, false).is_err());
}

/// PA-07: a Welcome into a group of more than 50 accounts (possible in a 1:1 chat, whose policy
/// has no account limit) is rejected before anything is stored.
#[test]
fn welcome_ueber_50_konten_hinterlaesst_nichts() {
    let ersteller = t("ersteller");
    let andere: Vec<T> = (0..50).map(|i| t(&format!("konto{i}"))).collect();
    let mut g = Gruppe::erstellen(&ersteller.a, &ersteller.g).unwrap();
    let pakete: Vec<Vec<u8>> = andere.iter().map(paket).collect();
    let refs: Vec<&[u8]> = pakete.iter().map(Vec::as_slice).collect();
    let w = g
        .hinzufuegen(&ersteller.a, &ersteller.g, &refs)
        .unwrap()
        .welcome
        .unwrap();
    g.bestaetigt(&ersteller.a).unwrap();
    let x = &andere[49];
    assert_eq!(
        Gruppe::beitreten(&x.a, &w).err(),
        Some(kern::Fehler::Regel("more than 50 accounts"))
    );
    // Only the consumed key package is gone; no group state was stored.
    assert!(Gruppe::laden(&x.a, g.id()).unwrap().is_none());
    assert_eq!(x.a.eintraege(), 0);
}

/// Names of the accounts: (by, added, left, removed).
fn namen(w: &Kontowechsel) -> (&str, Vec<&str>, Vec<&str>, Vec<&str>) {
    fn n(l: &[Kontoangabe]) -> Vec<&str> {
        l.iter().map(|k| k.benutzername.as_str()).collect()
    }
    (
        &w.durch.benutzername,
        n(&w.hinzugefuegt),
        n(&w.verlassen),
        n(&w.entfernt),
    )
}

fn wechsel(e: Eingang) -> Kontowechsel {
    match e {
        Eingang::Commit { wechsel, .. } => wechsel,
        x => panic!("no commit: {x:?}"),
    }
}

/// AE-29: every member derives the same account change from the commit; devices, updates and a
/// key change under the same username are none.
#[test]
fn kontowechsel_aus_commits() {
    let (alice, bob, carol, dave) = (t("alice"), t("bob"), t("carol"), t("dave"));
    let info = Gruppeninfo {
        name: "Team".into(),
        admins: vec![hash(&alice)],
    };
    let mut ga = Gruppe::erstellen_mit_info(&alice.a, &alice.g, &info).unwrap();
    let aus = ga
        .hinzufuegen(&alice.a, &alice.g, &[&paket(&bob), &paket(&carol)])
        .unwrap();
    let w = ga.bestaetigt(&alice.a).unwrap();
    assert_eq!(namen(&w), ("alice", vec!["bob", "carol"], vec![], vec![]));
    assert_eq!(
        w.hinzugefuegt[0].identitaet,
        bob.g
            .nachweis()
            .inhalt
            .konto
            .tls_serialize_detached()
            .unwrap()
    );
    let welcome = aus.welcome.unwrap();
    let mut gb = Gruppe::beitreten(&bob.a, &welcome).unwrap();
    let mut gc = Gruppe::beitreten(&carol.a, &welcome).unwrap();

    // Own and foreign view of one commit agree.
    let c = ga
        .hinzufuegen(&alice.a, &alice.g, &[&paket(&dave)])
        .unwrap();
    let eigen = ga.bestaetigt(&alice.a).unwrap();
    let fremd = wechsel(gb.verarbeiten(&bob.a, &c.commit, true).unwrap());
    gc.verarbeiten(&carol.a, &c.commit, true).unwrap();
    let mut gd = Gruppe::beitreten(&dave.a, &c.welcome.unwrap()).unwrap();
    assert_eq!(eigen, fremd);
    assert_eq!(namen(&fremd), ("alice", vec!["dave"], vec![], vec![]));

    // Update: no change.
    let c = gb.aktualisieren(&bob.a, &bob.g).unwrap();
    assert!(gb.bestaetigt(&bob.a).unwrap().ist_leer());
    for (g, x) in [(&mut ga, &alice), (&mut gc, &carol), (&mut gd, &dave)] {
        assert!(wechsel(g.verarbeiten(&x.a, &c.commit, true).unwrap()).ist_leer());
    }

    // Dave is removed by the admin and sees that himself.
    let idx = gd.eigener_index();
    let c = ga.entfernen(&alice.a, &alice.g, &[idx]).unwrap();
    ga.bestaetigt(&alice.a).unwrap();
    for (g, x) in [(&mut gb, &bob), (&mut gc, &carol), (&mut gd, &dave)] {
        let w = wechsel(g.verarbeiten(&x.a, &c.commit, true).unwrap());
        assert_eq!(namen(&w), ("alice", vec![], vec![], vec!["dave"]));
    }

    // Carol leaves, Bob commits it: left, not removed by Bob.
    for p in gc.verlassen(&carol.a, &carol.g).unwrap() {
        ga.verarbeiten(&alice.a, &p, false).unwrap();
        gb.verarbeiten(&bob.a, &p, false).unwrap();
    }
    let c = gb
        .vorschlaege_festschreiben(&bob.a, &bob.g)
        .unwrap()
        .unwrap();
    let w = gb.bestaetigt(&bob.a).unwrap();
    assert_eq!(namen(&w), ("bob", vec![], vec!["carol"], vec![]));
    for (g, x) in [(&mut ga, &alice), (&mut gc, &carol)] {
        assert_eq!(
            wechsel(g.verarbeiten(&x.a, &c.commit, true).unwrap()),
            w,
            "the leaver and the others agree"
        );
    }
}

#[test]
fn kontowechsel_geraete_und_neue_schluessel() {
    let alice = t("alice");
    let konto = Konto::neu("bob").unwrap();
    let geraet = || T {
        a: Anbieter::neu().unwrap(),
        g: Geraet::neu(&konto).unwrap(),
    };
    let (bob, bob2) = (geraet(), geraet());
    let info = Gruppeninfo {
        name: "Team".into(),
        admins: vec![hash(&alice)],
    };
    let mut ga = Gruppe::erstellen_mit_info(&alice.a, &alice.g, &info).unwrap();
    let aus = ga.hinzufuegen(&alice.a, &alice.g, &[&paket(&bob)]).unwrap();
    ga.bestaetigt(&alice.a).unwrap();
    let mut gb = Gruppe::beitreten(&bob.a, &aus.welcome.unwrap()).unwrap();

    // Second device of Bob joins, one device goes: Bob stays a member.
    let c = gb.hinzufuegen(&bob.a, &bob.g, &[&paket(&bob2)]).unwrap();
    assert!(gb.bestaetigt(&bob.a).unwrap().ist_leer());
    assert!(wechsel(ga.verarbeiten(&alice.a, &c.commit, true).unwrap()).ist_leer());
    let mut gb2 = Gruppe::beitreten(&bob2.a, &c.welcome.unwrap()).unwrap();
    let c = ga
        .entfernen(&alice.a, &alice.g, &[gb.eigener_index()])
        .unwrap();
    assert!(ga.bestaetigt(&alice.a).unwrap().ist_leer());
    assert!(wechsel(gb2.verarbeiten(&bob2.a, &c.commit, true).unwrap()).ist_leer());

    // Old account „bob“ goes and a new one of that name comes in the same commit.
    for p in gb2.verlassen(&bob2.a, &bob2.g).unwrap() {
        ga.verarbeiten(&alice.a, &p, false).unwrap();
    }
    let neu = t("bob");
    ga.hinzufuegen(&alice.a, &alice.g, &[&paket(&neu)]).unwrap();
    let w = ga.bestaetigt(&alice.a).unwrap();
    assert_eq!(ga.mitglieder().unwrap().len(), 2);
    assert!(w.ist_leer());
}
