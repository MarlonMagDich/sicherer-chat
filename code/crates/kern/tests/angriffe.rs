//! Attack tests (BA-13 T07, threat model B-01–B-04): forged commit, replay, stale epoch,
//! foreign leaf and credentials without a valid ML-DSA-65 co-signature. Every attack must be
//! rejected and leave the victim's group usable.

use kern::gruppe::{Eingang, Gruppe};
use kern::identitaet::{Geraet, Konto};
use kern::nachricht::{Empfangen, empfangen, senden};
use kern::{Anbieter, Fehler, schluesselpakete};

struct Geraetsatz {
    a: Anbieter,
    g: Geraet,
}

fn neu(name: &str) -> Geraetsatz {
    let konto = Konto::neu(name).unwrap();
    Geraetsatz {
        a: Anbieter::neu().unwrap(),
        g: Geraet::neu(&konto).unwrap(),
    }
}

fn paket(t: &Geraetsatz) -> Vec<u8> {
    schluesselpakete::erzeugen(&t.a, &t.g, 1).unwrap().remove(0)
}

/// Group of `n` devices (index 0 created it); all at epoch 1.
fn gruppe(n: usize) -> (Vec<Geraetsatz>, Vec<Gruppe>) {
    let t: Vec<_> = (0..n).map(|i| neu(&format!("nutzer{i}"))).collect();
    let mut g0 = Gruppe::erstellen(&t[0].a, &t[0].g).unwrap();
    let pakete: Vec<_> = t[1..].iter().map(paket).collect();
    let refs: Vec<&[u8]> = pakete.iter().map(Vec::as_slice).collect();
    let w = g0
        .hinzufuegen(&t[0].a, &t[0].g, &refs)
        .unwrap()
        .welcome
        .unwrap();
    g0.bestaetigt(&t[0].a).unwrap();
    let mut gs = vec![g0];
    for x in &t[1..] {
        gs.push(Gruppe::beitreten(&x.a, &w).unwrap());
    }
    (t, gs)
}

/// The victim `i` still exchanges messages with member `von` after an attack.
fn noch_nutzbar(t: &[Geraetsatz], gs: &mut [Gruppe], von: usize, i: usize) {
    let m = senden(&mut gs[von], &t[von].a, &t[von].g, b"weiter").unwrap();
    match empfangen(&mut gs[i], &t[i].a, &m, false).unwrap() {
        Empfangen::Nachricht { daten, .. } => assert_eq!(daten, b"weiter"),
        e => panic!("expected message, got {e:?}"),
    }
}

/// Key package with a chosen credential, signed by `t`'s device key.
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
fn gefaelschter_commit() {
    let (t, mut gs) = gruppe(3);
    let aus = gs[0].aktualisieren(&t[0].a, &t[0].g).unwrap();
    // Every single flipped byte in the second half (ciphertext, tag) is rejected.
    for i in (aus.commit.len() / 2..aus.commit.len()).step_by(97) {
        let mut c = aus.commit.clone();
        c[i] ^= 0x01;
        assert!(gs[1].verarbeiten(&t[1].a, &c, true).is_err(), "byte {i}");
        assert_eq!(gs[1].epoche(), 1);
    }
    // A commit from a different group with the same members' roles is not accepted.
    let fremd = neu("mallory");
    let mut gm = Gruppe::erstellen(&fremd.a, &fremd.g).unwrap();
    let c = gm.aktualisieren(&fremd.a, &fremd.g).unwrap().commit;
    assert!(gs[1].verarbeiten(&t[1].a, &c, true).is_err());
    // Truncated commit.
    assert!(
        gs[1]
            .verarbeiten(&t[1].a, &aus.commit[..aus.commit.len() - 1], true)
            .is_err()
    );
    assert_eq!(gs[1].epoche(), 1);
    // The genuine commit still works afterwards.
    gs[0].bestaetigt(&t[0].a).unwrap();
    assert!(matches!(
        gs[1].verarbeiten(&t[1].a, &aus.commit, true).unwrap(),
        Eingang::Commit { epoche: 2, .. }
    ));
    noch_nutzbar(&t, &mut gs, 0, 1);
}

#[test]
fn wiedereinspielung() {
    let (t, mut gs) = gruppe(2);
    // Replayed application message: the key of that generation is already consumed.
    let m = senden(&mut gs[0], &t[0].a, &t[0].g, b"einmal").unwrap();
    assert!(empfangen(&mut gs[1], &t[1].a, &m, false).is_ok());
    assert!(empfangen(&mut gs[1], &t[1].a, &m, false).is_err());
    // Replayed commit after it was merged: rejected, epoch unchanged.
    let aus = gs[0].aktualisieren(&t[0].a, &t[0].g).unwrap();
    gs[0].bestaetigt(&t[0].a).unwrap();
    gs[1].verarbeiten(&t[1].a, &aus.commit, true).unwrap();
    assert!(gs[1].verarbeiten(&t[1].a, &aus.commit, true).is_err());
    assert_eq!(gs[1].epoche(), 2);
    noch_nutzbar(&t, &mut gs, 0, 1);
    // A replayed Welcome cannot overwrite the group the device already joined.
    let carol = neu("carol");
    let bob = neu("bob");
    let mut g = Gruppe::erstellen(&carol.a, &carol.g).unwrap();
    let w = g
        .hinzufuegen(&carol.a, &carol.g, &[&paket(&bob)])
        .unwrap()
        .welcome
        .unwrap();
    g.bestaetigt(&carol.a).unwrap();
    let mut gb = Gruppe::beitreten(&bob.a, &w).unwrap();
    let m = senden(&mut g, &carol.a, &carol.g, b"vorher").unwrap();
    assert!(Gruppe::beitreten(&bob.a, &w).is_err());
    assert!(empfangen(&mut gb, &bob.a, &m, false).is_ok());
}

#[test]
fn veraltete_epoche() {
    let (t, mut gs) = gruppe(3);
    // Two commits for the same epoch: after the first is merged, the second is stale.
    let a = gs[0].aktualisieren(&t[0].a, &t[0].g).unwrap();
    let b = gs[1].aktualisieren(&t[1].a, &t[1].g).unwrap();
    gs[0].bestaetigt(&t[0].a).unwrap();
    gs[2].verarbeiten(&t[2].a, &a.commit, true).unwrap();
    assert!(gs[2].verarbeiten(&t[2].a, &b.commit, true).is_err());
    assert_eq!(gs[2].epoche(), 2);
    // Application messages older than `max_past_epochs` (5) are rejected.
    let alt = senden(&mut gs[1], &t[1].a, &t[1].g, b"alt").unwrap();
    gs[1].verworfen(&t[1].a).unwrap();
    gs[1].verarbeiten(&t[1].a, &a.commit, true).unwrap();
    for _ in 0..6 {
        let c = gs[0].aktualisieren(&t[0].a, &t[0].g).unwrap();
        gs[0].bestaetigt(&t[0].a).unwrap();
        gs[1].verarbeiten(&t[1].a, &c.commit, true).unwrap();
        gs[2].verarbeiten(&t[2].a, &c.commit, true).unwrap();
    }
    assert_eq!(gs[2].epoche(), 8);
    assert!(empfangen(&mut gs[2], &t[2].a, &alt, false).is_err());
    noch_nutzbar(&t, &mut gs, 1, 2);
}

#[test]
fn fremdes_blatt() {
    let (t, mut gs) = gruppe(2);
    let carol = neu("carol");
    let dave = neu("dave");
    // Carol's valid, co-signed credential on a leaf whose signature key is Dave's.
    let p = paket_mit(&dave, carol.g.nachweis().credential().unwrap());
    assert!(gs[0].hinzufuegen(&t[0].a, &t[0].g, &[&p]).is_err());
    assert!(!gs[0].hat_offenen_commit());
    // The same via a key package of the victim's own leaf key with a foreign credential.
    let p = paket_mit(&t[1], carol.g.nachweis().credential().unwrap());
    assert!(gs[0].hinzufuegen(&t[0].a, &t[0].g, &[&p]).is_err());
    // A commit from an outsider who learned the group id but is no member.
    let mut gm = Gruppe::erstellen(&dave.a, &dave.g).unwrap();
    let w = gm
        .hinzufuegen(&dave.a, &dave.g, &[&paket(&carol)])
        .unwrap()
        .commit;
    assert!(gs[1].verarbeiten(&t[1].a, &w, true).is_err());
    assert_eq!(gs[1].mitglieder().unwrap().len(), 2);
    noch_nutzbar(&t, &mut gs, 0, 1);
}

#[test]
fn ohne_gueltige_mldsa_mitsignatur() {
    let (t, mut gs) = gruppe(2);
    let carol = neu("carol");
    let mallory = neu("mallory");

    // Empty ML-DSA-65 signature.
    let mut n = carol.g.nachweis().clone();
    n.sig_mldsa = Vec::new().into();
    let p = paket_mit(&carol, n.credential().unwrap());
    assert!(gs[0].hinzufuegen(&t[0].a, &t[0].g, &[&p]).is_err());

    // ML-DSA-65 signature of another account over another credential.
    let mut n = carol.g.nachweis().clone();
    n.sig_mldsa = mallory.g.nachweis().sig_mldsa.clone();
    let p = paket_mit(&carol, n.credential().unwrap());
    assert_eq!(
        gs[0].hinzufuegen(&t[0].a, &t[0].g, &[&p]).err(),
        Some(Fehler::Signatur("account ml-dsa-65"))
    );

    // Ed25519 signature valid, ML-DSA-65 key replaced by the attacker's (classical-only
    // forgery: the co-signature no longer verifies under the identity in the credential).
    let mut n = carol.g.nachweis().clone();
    n.inhalt.konto.mldsa65 = mallory.g.nachweis().inhalt.konto.mldsa65.clone();
    let p = paket_mit(&carol, n.credential().unwrap());
    assert!(gs[0].hinzufuegen(&t[0].a, &t[0].g, &[&p]).is_err());
    assert!(!gs[0].hat_offenen_commit());
    assert_eq!(gs[0].mitglieder().unwrap().len(), 2);
    noch_nutzbar(&t, &mut gs, 1, 0);
}

/// PA-03: the server's commit flag is chosen by the depositor; a commit stored as an
/// application item (or the reverse) is rejected before it touches the group state.
#[test]
fn falsches_commit_kennzeichen() {
    let (t, mut gs) = gruppe(2);
    let aus = gs[0].aktualisieren(&t[0].a, &t[0].g).unwrap();
    gs[0].bestaetigt(&t[0].a).unwrap();
    assert!(gs[1].verarbeiten(&t[1].a, &aus.commit, false).is_err());
    assert_eq!(gs[1].epoche(), 1);
    assert!(gs[1].verarbeiten(&t[1].a, &aus.commit, true).is_ok());
    let m = senden(&mut gs[0], &t[0].a, &t[0].g, b"als commit").unwrap();
    assert!(empfangen(&mut gs[1], &t[1].a, &m, true).is_err());
    assert!(empfangen(&mut gs[1], &t[1].a, &m, false).is_ok());
    noch_nutzbar(&t, &mut gs, 0, 1);
}

/// PA-02: a replayed or forged commit must not discard the own pending commit; only a valid
/// foreign commit (merged) replaces it.
#[test]
fn offener_commit_bleibt_bei_muell() {
    let (t, mut gs) = gruppe(3);
    let alt = gs[1].aktualisieren(&t[1].a, &t[1].g).unwrap();
    gs[1].bestaetigt(&t[1].a).unwrap();
    gs[0].verarbeiten(&t[0].a, &alt.commit, true).unwrap();
    gs[2].verarbeiten(&t[2].a, &alt.commit, true).unwrap();
    let eigen = gs[0].aktualisieren(&t[0].a, &t[0].g).unwrap();
    let mut kaputt = eigen.commit.clone();
    let n = kaputt.len();
    kaputt[n - 10] ^= 0x01;
    for muell in [&alt.commit, &kaputt, &vec![0u8; 64]] {
        assert!(gs[0].verarbeiten(&t[0].a, muell, true).is_err());
        assert!(gs[0].hat_offenen_commit());
    }
    // The own commit still merges and the others follow it.
    gs[0].bestaetigt(&t[0].a).unwrap();
    gs[1].verarbeiten(&t[1].a, &eigen.commit, true).unwrap();
    assert_eq!((gs[0].epoche(), gs[1].epoche()), (3, 3));
    noch_nutzbar(&t, &mut gs, 0, 1);
    // A valid foreign commit of the same epoch wins and clears the pending one.
    let verlierer = gs[0].aktualisieren(&t[0].a, &t[0].g).unwrap();
    gs[2].verarbeiten(&t[2].a, &eigen.commit, true).unwrap();
    let sieger = gs[2].aktualisieren(&t[2].a, &t[2].g).unwrap();
    gs[2].bestaetigt(&t[2].a).unwrap();
    gs[0].verarbeiten(&t[0].a, &sieger.commit, true).unwrap();
    assert!(!gs[0].hat_offenen_commit());
    gs[1].verarbeiten(&t[1].a, &sieger.commit, true).unwrap();
    assert!(gs[1].verarbeiten(&t[1].a, &verlierer.commit, true).is_err());
    noch_nutzbar(&t, &mut gs, 2, 0);
}

/// PA-01: the username in a credential is chosen by its account. A member must not add an own
/// further device named like another member; a second device under the own name is fine.
#[test]
fn geraet_mit_fremdem_namen() {
    use kern::identitaet::{GeraetInhalt, Geraetenachweis, KONTEXT_GERAET, NACHWEIS_VERSION};
    use openmls::prelude::tls_codec::Serialize as _;
    let alice = neu("alice");
    let mallory = Konto::neu("mallory").unwrap();
    let m1 = Geraetsatz {
        a: Anbieter::neu().unwrap(),
        g: Geraet::neu(&mallory).unwrap(),
    };
    let mut ga = Gruppe::erstellen(&alice.a, &alice.g).unwrap();
    let w = ga
        .hinzufuegen(&alice.a, &alice.g, &[&paket(&m1)])
        .unwrap()
        .welcome
        .unwrap();
    ga.bestaetigt(&alice.a).unwrap();
    let mut gm = Gruppe::beitreten(&m1.a, &w).unwrap();
    // Device credential of Mallory's account that names "alice".
    let geraet = |name: &str| {
        let (privat, oeffentlich) = Geraet::schluessel_erzeugen().unwrap();
        let inhalt = GeraetInhalt {
            version: NACHWEIS_VERSION,
            benutzername: name.as_bytes().to_vec().into(),
            geraet_id: [7; 16],
            geraet_ed25519: oeffentlich.into(),
            konto: mallory.identitaet(),
        };
        let (ed, ml) = mallory
            .signieren(KONTEXT_GERAET, &inhalt.tls_serialize_detached().unwrap())
            .unwrap();
        let n = Geraetenachweis {
            inhalt,
            sig_ed25519: ed.into(),
            sig_mldsa: ml.into(),
        };
        Geraetsatz {
            a: Anbieter::neu().unwrap(),
            g: Geraet::aus_nachweis(n, privat).unwrap(),
        }
    };
    let falsch = paket(&geraet("alice"));
    assert_eq!(
        gm.hinzufuegen(&m1.a, &m1.g, &[&falsch]).err(),
        Some(Fehler::Regel("account with two usernames"))
    );
    assert!(!gm.hat_offenen_commit());
    assert!(ga.hinzufuegen(&alice.a, &alice.g, &[&falsch]).is_err());
    assert!(!ga.hat_offenen_commit());
    // Same account, same name: a normal further device.
    let richtig = geraet("mallory");
    let aus = gm.hinzufuegen(&m1.a, &m1.g, &[&paket(&richtig)]).unwrap();
    gm.bestaetigt(&m1.a).unwrap();
    ga.verarbeiten(&alice.a, &aus.commit, true).unwrap();
    assert_eq!(ga.mitglieder().unwrap().len(), 3);
}

/// PA-05: a contact cannot kill or downgrade a 1:1 chat with ReInit; ReInit only to allowed
/// suites (0x004E).
#[test]
fn reinit_im_einzelchat() {
    let (t, mut gs) = gruppe(2);
    let schwach = openmls::prelude::Ciphersuite::MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519;
    assert_eq!(
        gs[1].reinit_vorschlagen(&t[1].a, &t[1].g, schwach).err(),
        Some(Fehler::Regel("suite not allowed"))
    );
    let p = gs[1]
        .reinit_vorschlagen(&t[1].a, &t[1].g, kern::SUITE)
        .unwrap();
    assert_eq!(
        gs[0].verarbeiten(&t[0].a, &p, false).err(),
        Some(Fehler::Regel("proposal not allowed in a 1:1 chat"))
    );
    // Nothing stored: the next commit of member 0 carries no ReInit and works.
    let aus = gs[0].aktualisieren(&t[0].a, &t[0].g).unwrap();
    gs[0].bestaetigt(&t[0].a).unwrap();
    gs[1].verworfen(&t[1].a).unwrap();
    gs[1].verarbeiten(&t[1].a, &aus.commit, true).unwrap();
    noch_nutzbar(&t, &mut gs, 0, 1);
}
