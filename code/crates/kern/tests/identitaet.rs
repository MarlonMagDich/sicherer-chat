//! Identity and device credential (BA-03 T01).

use kern::Fehler;
use kern::identitaet::*;
use openmls_traits::signatures::Signer as _;

#[test]
fn nachweis_gueltig_und_manipulation_erkannt() {
    let konto = Konto::neu("alice").unwrap();
    let geraet = Geraet::neu(&konto).unwrap();
    let cwk = geraet.credential_mit_schluessel().unwrap();
    let n = pruefen(&cwk.credential, Some(cwk.signature_key.as_slice())).unwrap();
    assert_eq!(n.inhalt.benutzername(), b"alice");
    assert_eq!(n.inhalt.konto, konto.identitaet());

    // Wrong leaf key.
    assert!(pruefen(&cwk.credential, Some(&[0u8; 32])).is_err());

    // Tampered username: both signatures must fail.
    let mut falsch = geraet.nachweis().clone();
    falsch.inhalt.benutzername = b"mallory".to_vec().into();
    assert_eq!(
        pruefen(&falsch.credential().unwrap(), None),
        Err(Fehler::Signatur("account ed25519"))
    );

    // Valid Ed25519 but forged ML-DSA co-signature.
    let mut falsch = geraet.nachweis().clone();
    let mut s = falsch.sig_mldsa.as_slice().to_vec();
    s[10] ^= 1;
    falsch.sig_mldsa = s.into();
    assert_eq!(
        pruefen(&falsch.credential().unwrap(), None),
        Err(Fehler::Signatur("account ml-dsa-65"))
    );

    // Unknown payload version.
    let mut falsch = geraet.nachweis().clone();
    falsch.inhalt.version = 2;
    assert_eq!(
        pruefen(&falsch.credential().unwrap(), None),
        Err(Fehler::Version(2))
    );
}

#[test]
fn export_import() {
    let konto = Konto::neu("bob").unwrap();
    let zurueck = Konto::importieren(&konto.exportieren().unwrap()).unwrap();
    assert_eq!(zurueck.identitaet(), konto.identitaet());
    let geraet = Geraet::neu(&zurueck).unwrap();
    let g2 = Geraet::importieren(&geraet.exportieren().unwrap()).unwrap();
    assert_eq!(g2.id(), geraet.id());
    assert_eq!(g2.sign(b"x").unwrap(), geraet.sign(b"x").unwrap());
    assert!(Konto::neu("").is_err());
}
