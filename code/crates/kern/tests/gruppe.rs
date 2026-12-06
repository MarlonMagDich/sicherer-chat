//! Group lifecycle with server-ordered commits (BA-03 T04).

use kern::gruppe::{Eingang, Gruppe};
use kern::identitaet::{Geraet, Konto};
use kern::{Anbieter, postfach, schluesselpakete};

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

#[test]
fn lebenszyklus() {
    let (alice, bob, carol) = (t("alice"), t("bob"), t("carol"));
    let mut ga = Gruppe::erstellen(&alice.a, &alice.g).unwrap();
    assert_eq!(ga.id().len(), 32);

    let aus = ga.hinzufuegen(&alice.a, &alice.g, &[&paket(&bob)]).unwrap();
    assert!(ga.hat_offenen_commit());
    assert_eq!(aus.epoche, 0);
    ga.bestaetigt(&alice.a).unwrap();
    let mut gb = Gruppe::beitreten(&bob.a, &aus.welcome.unwrap()).unwrap();
    assert_eq!((ga.epoche(), gb.epoche()), (1, 1));
    assert_eq!(gb.mitglieder().unwrap().len(), 2);

    // Competing commits in epoch 1: the server acks Alice's, Bob's is discarded.
    let a1 = ga.aktualisieren(&alice.a, &alice.g).unwrap();
    let b1 = gb.hinzufuegen(&bob.a, &bob.g, &[&paket(&carol)]).unwrap();
    assert_eq!(a1.epoche, b1.epoche);
    let alt = postfach::ableiten(&ga, &alice.a).unwrap();
    assert_ne!(*a1.neuer_token, *alt.token);
    ga.bestaetigt(&alice.a).unwrap();
    // The token handed to the server before the merge is the new epoch's token.
    assert_eq!(
        *a1.neuer_token,
        *postfach::ableiten(&ga, &alice.a).unwrap().token
    );
    assert_eq!(
        gb.verarbeiten(&bob.a, &a1.commit, true).unwrap(),
        Eingang::Commit {
            epoche: 2,
            entfernt: false
        }
    );
    assert!(!gb.hat_offenen_commit());
    assert_eq!(
        *a1.neuer_token,
        *postfach::ableiten(&gb, &bob.a).unwrap().token
    );
    // The Welcome of a rejected commit is never sent (only after the ack).
    drop(b1);

    // Retry in the new epoch.
    let b2 = gb.hinzufuegen(&bob.a, &bob.g, &[&paket(&carol)]).unwrap();
    gb.bestaetigt(&bob.a).unwrap();
    ga.verarbeiten(&alice.a, &b2.commit, true).unwrap();
    let mut gc = Gruppe::beitreten(&carol.a, &b2.welcome.unwrap()).unwrap();
    assert_eq!((ga.epoche(), gb.epoche(), gc.epoche()), (3, 3, 3));

    // Remove Bob.
    let idx = gb.eigener_index();
    let r = ga.entfernen(&alice.a, &alice.g, &[idx]).unwrap();
    ga.bestaetigt(&alice.a).unwrap();
    assert_eq!(
        gb.verarbeiten(&bob.a, &r.commit, true).unwrap(),
        Eingang::Commit {
            epoche: 4,
            entfernt: true
        }
    );
    assert!(!gb.aktiv());
    gc.verarbeiten(&carol.a, &r.commit, true).unwrap();
    assert_eq!(gc.mitglieder().unwrap().len(), 2);

    // Reload from exported state.
    let a2 = Anbieter::importieren(&alice.a.exportieren().unwrap()).unwrap();
    let geladen = Gruppe::laden(&a2, ga.id()).unwrap().unwrap();
    assert_eq!(geladen.epoche(), 4);

    // ReInit hook produces a proposal the others accept.
    let p = ga
        .reinit_vorschlagen(&alice.a, &alice.g, kern::SUITE)
        .unwrap();
    assert_eq!(
        gc.verarbeiten(&carol.a, &p, false).unwrap(),
        Eingang::Vorschlag
    );
}
