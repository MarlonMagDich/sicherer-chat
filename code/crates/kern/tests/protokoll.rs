//! Protocol tests (BA-03 T09): group sizes, 1000 messages with out-of-order and late delivery,
//! PCS via Update, removal, competing commits, tampering and version mismatch.

use kern::gruppe::{Eingang, Gruppe};
use kern::identitaet::{Geraet, Konto};
use kern::nachricht::{Empfangen, empfangen, senden, senden_mit_version};
use kern::umschlag::{Art, Postfachschluessel, oeffnen, verschliessen};
use kern::{Anbieter, Fehler, schluesselpakete};

struct Geraetsatz {
    a: Anbieter,
    g: Geraet,
    konto: Konto,
}

fn neu(name: &str) -> Geraetsatz {
    let konto = Konto::neu(name).unwrap();
    Geraetsatz {
        a: Anbieter::neu().unwrap(),
        g: Geraet::neu(&konto).unwrap(),
        konto,
    }
}

fn paket(t: &Geraetsatz) -> Vec<u8> {
    schluesselpakete::erzeugen(&t.a, &t.g, 1).unwrap().remove(0)
}

/// Creator plus `weitere` joined members; returns devices and their groups (index 0 = creator).
fn gruppe(n: usize) -> (Vec<Geraetsatz>, Vec<Gruppe>) {
    let t: Vec<_> = (0..n).map(|i| neu(&format!("nutzer{i}"))).collect();
    let mut g0 = Gruppe::erstellen(&t[0].a, &t[0].g).unwrap();
    let pakete: Vec<_> = t[1..].iter().map(paket).collect();
    let refs: Vec<&[u8]> = pakete.iter().map(Vec::as_slice).collect();
    let aus = g0.hinzufuegen(&t[0].a, &t[0].g, &refs).unwrap();
    g0.bestaetigt(&t[0].a).unwrap();
    let w = aus.welcome.unwrap();
    let mut gs = vec![g0];
    for x in &t[1..] {
        gs.push(Gruppe::beitreten(&x.a, &w).unwrap());
    }
    (t, gs)
}

fn text(e: Empfangen) -> Vec<u8> {
    match e {
        Empfangen::Nachricht { daten, .. } => daten,
        e => panic!("expected message, got {e:?}"),
    }
}

/// Sends from `von`, all others receive; returns nothing, asserts plaintext.
fn rundruf(t: &[Geraetsatz], gs: &mut [Gruppe], von: usize, inhalt: &[u8]) {
    let m = senden(&mut gs[von], &t[von].a, &t[von].g, inhalt).unwrap();
    for i in (0..t.len()).filter(|i| *i != von) {
        assert_eq!(
            text(empfangen(&mut gs[i], &t[i].a, &m, false).unwrap()),
            inhalt
        );
    }
}

/// Commit from `von` (already created), acked, processed by everyone else.
fn verteilen(t: &[Geraetsatz], gs: &mut [Gruppe], von: usize, commit: &[u8]) {
    gs[von].bestaetigt(&t[von].a).unwrap();
    for i in (0..t.len()).filter(|i| *i != von) {
        assert!(matches!(
            gs[i].verarbeiten(&t[i].a, commit, true).unwrap(),
            Eingang::Commit { .. }
        ));
    }
}

#[test]
fn zwei_mitglieder() {
    let (t, mut gs) = gruppe(2);
    rundruf(&t, &mut gs, 0, b"Hallo");
    rundruf(&t, &mut gs, 1, b"Hallo zurueck");
    assert_eq!(gs[0].mitglieder().unwrap().len(), 2);
}

#[test]
fn fuenfzig_mitglieder() {
    let (t, mut gs) = gruppe(50);
    assert!(gs.iter().all(|g| g.epoche() == 1));
    rundruf(&t, &mut gs, 17, b"an alle");
    let u = gs[42].aktualisieren(&t[42].a, &t[42].g).unwrap();
    verteilen(&t, &mut gs, 42, &u.commit);
    assert!(gs.iter().all(|g| g.epoche() == 2));
    rundruf(&t, &mut gs, 0, b"nach Update");
    assert_eq!(gs[49].mitglieder().unwrap().len(), 50);
}

#[test]
fn tausend_nachrichten_ausser_reihe_und_spaet() {
    let (t, mut gs) = gruppe(2);
    let (a, b) = (&t[0], &t[1]);
    let mut alle = Vec::new();
    for i in 0..1000u32 {
        let inhalt = format!("Nachricht {i}").into_bytes();
        alle.push((senden(&mut gs[0], &a.a, &a.g, &inhalt).unwrap(), inhalt));
    }
    // Deliver in blocks of 100, each block reversed (out of order within the tolerance);
    // hold back the last block until after an epoch change (late delivery).
    let (frueh, spaet) = alle.split_at(900);
    for block in frueh.chunks(100) {
        for (m, inhalt) in block.iter().rev() {
            assert_eq!(
                &text(empfangen(&mut gs[1], &b.a, m, false).unwrap()),
                inhalt
            );
        }
    }
    let u = gs[0].aktualisieren(&a.a, &a.g).unwrap();
    verteilen(&t, &mut gs, 0, &u.commit);
    for (m, inhalt) in spaet.iter().rev() {
        assert_eq!(
            &text(empfangen(&mut gs[1], &b.a, m, false).unwrap()),
            inhalt
        );
    }
    // Replay is rejected (keys deleted after use).
    assert!(empfangen(&mut gs[1], &b.a, &alle[5].0, false).is_err());
}

#[test]
fn update_stellt_vertraulichkeit_wieder_her() {
    let (t, mut gs) = gruppe(3);
    // Attacker copies Bob's complete state.
    let kopie = Anbieter::importieren(&t[1].a.exportieren().unwrap()).unwrap();
    let mut angreifer = Gruppe::laden(&kopie, gs[1].id()).unwrap().unwrap();
    let m = senden(&mut gs[0], &t[0].a, &t[0].g, b"vor Update").unwrap();
    assert_eq!(
        text(empfangen(&mut angreifer, &kopie, &m, false).unwrap()),
        b"vor Update"
    );
    text(empfangen(&mut gs[1], &t[1].a, &m, false).unwrap());
    text(empfangen(&mut gs[2], &t[2].a, &m, false).unwrap());

    // Bob updates; the attacker cannot follow the commit nor read later messages.
    let u = gs[1].aktualisieren(&t[1].a, &t[1].g).unwrap();
    verteilen(&t, &mut gs, 1, &u.commit);
    assert!(angreifer.verarbeiten(&kopie, &u.commit, true).is_err());
    let m = senden(&mut gs[2], &t[2].a, &t[2].g, b"nach Update").unwrap();
    assert!(empfangen(&mut angreifer, &kopie, &m, false).is_err());
    assert_eq!(
        text(empfangen(&mut gs[0], &t[0].a, &m, false).unwrap()),
        b"nach Update"
    );
}

#[test]
fn entferntes_mitglied_liest_nicht_mehr() {
    let (t, mut gs) = gruppe(3);
    let bob = gs[1].eigener_index();
    let r = gs[0].entfernen(&t[0].a, &t[0].g, &[bob]).unwrap();
    gs[0].bestaetigt(&t[0].a).unwrap();
    gs[2].verarbeiten(&t[2].a, &r.commit, true).unwrap();
    assert_eq!(
        gs[1].verarbeiten(&t[1].a, &r.commit, true).unwrap(),
        Eingang::Commit {
            epoche: 2,
            entfernt: true
        }
    );
    let m = senden(&mut gs[2], &t[2].a, &t[2].g, b"ohne Bob").unwrap();
    assert!(empfangen(&mut gs[1], &t[1].a, &m, false).is_err());
    assert_eq!(
        text(empfangen(&mut gs[0], &t[0].a, &m, false).unwrap()),
        b"ohne Bob"
    );
}

#[test]
fn konkurrierende_commits_nur_bestaetigter_gilt() {
    let (t, mut gs) = gruppe(3);
    let b = gs[1].aktualisieren(&t[1].a, &t[1].g).unwrap();
    let c = gs[2].aktualisieren(&t[2].a, &t[2].g).unwrap();
    assert_eq!(b.epoche, c.epoche);
    // Server: Carol's commit came first; Bob gets `epoche_veraltet`.
    gs[2].bestaetigt(&t[2].a).unwrap();
    gs[1].verworfen(&t[1].a).unwrap();
    gs[1].verarbeiten(&t[1].a, &c.commit, true).unwrap();
    gs[0].verarbeiten(&t[0].a, &c.commit, true).unwrap();
    // Bob's stale commit is not accepted by anyone.
    assert!(gs[0].verarbeiten(&t[0].a, &b.commit, true).is_err());
    assert!(
        gs.iter()
            .all(|g| g.epoche() == 2 && !g.hat_offenen_commit())
    );
    rundruf(&t, &mut gs, 1, b"weiter");
    // Retry in the new epoch works.
    let b2 = gs[1].aktualisieren(&t[1].a, &t[1].g).unwrap();
    verteilen(&t, &mut gs, 1, &b2.commit);
    assert!(gs.iter().all(|g| g.epoche() == 3));
}

#[test]
fn manipulation_abgelehnt() {
    let (t, mut gs) = gruppe(2);
    let carol = neu("carol");

    // Key package whose credential has a forged ML-DSA co-signature.
    let mut n = carol.g.nachweis().clone();
    let mut s = n.sig_mldsa.as_slice().to_vec();
    s[0] ^= 0x80;
    n.sig_mldsa = s.into();
    let p = paket_mit(&carol, n.credential().unwrap());
    let e = gs[0].hinzufuegen(&t[0].a, &t[0].g, &[&p]);
    assert_eq!(e.err(), Some(Fehler::Signatur("account ml-dsa-65")));

    // Key package whose credential payload was altered (Ed25519 fails first).
    let mut n = carol.g.nachweis().clone();
    n.inhalt.geraet_id = [9; 16];
    let p = paket_mit(&carol, n.credential().unwrap());
    let e = gs[0].hinzufuegen(&t[0].a, &t[0].g, &[&p]);
    assert_eq!(e.err(), Some(Fehler::Signatur("account ed25519")));
    assert!(!gs[0].hat_offenen_commit());

    // Tampered MLS ciphertext.
    let mut m = senden(&mut gs[0], &t[0].a, &t[0].g, b"x").unwrap();
    let i = m.len() - 20;
    m[i] ^= 1;
    assert!(empfangen(&mut gs[1], &t[1].a, &m, false).is_err());

    // Tampered envelope and envelope to the wrong inbox key.
    let k = Postfachschluessel::neu(&carol.a).unwrap();
    let pk = k.ausweis(&carol.konto, carol.g.id()).unwrap();
    let pk = pk.pruefen(&carol.konto.identitaet()).unwrap().to_vec();
    let mut u = verschliessen(&t[0].a, &pk, Art::Welcome, b"w").unwrap();
    assert!(oeffnen(&carol.a, &k, &u).is_ok());
    u[40] ^= 1;
    assert!(oeffnen(&carol.a, &k, &u).is_err());
    let fremd = Postfachschluessel::neu(&carol.a).unwrap();
    let u = verschliessen(&t[0].a, &pk, Art::Welcome, b"w").unwrap();
    assert!(oeffnen(&carol.a, &fremd, &u).is_err());
}

fn paket_mit(t: &Geraetsatz, credential: openmls::prelude::Credential) -> Vec<u8> {
    use openmls::prelude::{tls_codec::Serialize as _, *};
    let cwk = CredentialWithKey {
        credential,
        signature_key: t.g.credential_mit_schluessel().unwrap().signature_key,
    };
    KeyPackage::builder()
        .key_package_lifetime(Lifetime::new(schluesselpakete::LEBENSDAUER))
        .leaf_node_capabilities(schluesselpakete::faehigkeiten())
        .build(kern::SUITE, &t.a, &t.g, cwk)
        .unwrap()
        .key_package()
        .tls_serialize_detached()
        .unwrap()
}

#[test]
fn versionskonflikt() {
    let (t, mut gs) = gruppe(2);
    let m = senden_mit_version(&mut gs[0], &t[0].a, &t[0].g, 2, b"v2").unwrap();
    assert_eq!(
        empfangen(&mut gs[1], &t[1].a, &m, false),
        Err(Fehler::Version(2))
    );
    let m = senden_mit_version(&mut gs[0], &t[0].a, &t[0].g, 0, b"v0").unwrap();
    assert_eq!(
        empfangen(&mut gs[1], &t[1].a, &m, false),
        Err(Fehler::Version(0))
    );

    let k = Postfachschluessel::neu(&t[1].a).unwrap();
    let mut u = verschliessen(&t[0].a, k.oeffentlich(), Art::Kontaktanfrage, b"hi").unwrap();
    u[0] = 7;
    assert_eq!(oeffnen(&t[1].a, &k, &u), Err(Fehler::Version(7)));

    let mut n = t[1].g.nachweis().clone();
    n.inhalt.version = 9;
    assert_eq!(
        kern::identitaet::pruefen(&n.credential().unwrap(), None),
        Err(Fehler::Version(9))
    );
}
