//! Real groups: name, admin roles, commit policy, leave by proposal (BA-08 T02).

use kern::gruppe::{Eingang, Gruppe};
use kern::gruppeninfo::{Gruppeninfo, konto_hash};
use kern::identitaet::{Geraet, Konto};
use kern::{Anbieter, schluesselpakete};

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
    assert_eq!(
        gc.verarbeiten(&carol.a, &c.commit, true).unwrap(),
        Eingang::Commit {
            epoche: ga.epoche(),
            entfernt: true
        }
    );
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
