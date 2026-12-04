//! Key packages (BA-03 T03).

use kern::identitaet::{Geraet, Konto};
use kern::schluesselpakete::{self, STAPEL, faehigkeiten, pruefen};
use kern::{Anbieter, Fehler, SUITE};
use openmls::prelude::{tls_codec::Serialize as _, *};

fn geraet(name: &str) -> (Anbieter, Geraet) {
    let g = Geraet::neu(&Konto::neu(name).unwrap()).unwrap();
    (Anbieter::neu().unwrap(), g)
}

#[test]
fn stapel_gueltig() {
    let (a, g) = geraet("alice");
    let s = schluesselpakete::stapel(&a, &g).unwrap();
    assert_eq!(s.einmal.len(), STAPEL);
    let p = pruefen(&a, &s.letzte_zuflucht).unwrap();
    assert!(p.paket.last_resort());
    assert_eq!(p.nachweis.inhalt.geraet_id, g.id());
    for roh in &s.einmal {
        assert!(!pruefen(&a, roh).unwrap().paket.last_resort());
    }
    let l = p.paket.life_time();
    assert!(l.not_after() - l.not_before() <= 30 * 86400 + 3600);
}

/// Builds a package with arbitrary parameters, signed correctly by the leaf key.
fn bauen(
    a: &Anbieter,
    g: &Geraet,
    suite: Ciphersuite,
    lebensdauer: u64,
    cwk: CredentialWithKey,
) -> Vec<u8> {
    KeyPackage::builder()
        .key_package_lifetime(Lifetime::new(lebensdauer))
        .leaf_node_capabilities(Capabilities::new(
            None,
            Some(&[suite]),
            None,
            None,
            Some(&[CredentialType::Basic]),
        ))
        .build(suite, a, g, cwk)
        .unwrap()
        .key_package()
        .tls_serialize_detached()
        .unwrap()
}

#[test]
fn abweichungen_abgelehnt() {
    let (a, g) = geraet("bob");
    let cwk = g.credential_mit_schluessel().unwrap();
    let tag = 86400;

    let p = bauen(&a, &g, SUITE, 90 * tag, cwk.clone());
    assert_eq!(pruefen(&a, &p).err(), Some(Fehler::Regel("lifetime")));

    let alt = Ciphersuite::MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519;
    let p = bauen(&a, &g, alt, tag, cwk.clone());
    assert_eq!(pruefen(&a, &p).err(), Some(Fehler::Regel("ciphersuite")));

    // Tampered credential (username changed after the account signed it).
    let mut n = g.nachweis().clone();
    n.inhalt.benutzername = b"mallory".to_vec().into();
    let falsch = CredentialWithKey {
        credential: n.credential().unwrap(),
        signature_key: cwk.signature_key.clone(),
    };
    let p = bauen(&a, &g, SUITE, tag, falsch);
    assert_eq!(
        pruefen(&a, &p).err(),
        Some(Fehler::Signatur("account ed25519"))
    );

    // Credential of another device under this leaf key.
    let (_, fremd) = geraet("carol");
    let falsch = CredentialWithKey {
        credential: fremd.nachweis().credential().unwrap(),
        signature_key: cwk.signature_key.clone(),
    };
    let p = bauen(&a, &g, SUITE, tag, falsch);
    assert!(matches!(pruefen(&a, &p), Err(Fehler::Regel(_))));

    // Bit flip in a valid package breaks the MLS signature.
    let mut p = bauen(&a, &g, SUITE, tag, cwk);
    let i = p.len() - 10;
    p[i] ^= 1;
    assert!(pruefen(&a, &p).is_err());
    assert_eq!(faehigkeiten().ciphersuites().len(), 1);
}
