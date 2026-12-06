//! Release signatures (BA-10): round trip, tampering, wrong key, malformed input.

use kern::release;

#[test]
fn signatur_rundreise_und_manipulation() {
    let geheim = release::neu().unwrap();
    let oeff = release::oeffentlich(&geheim).unwrap();
    assert_eq!(oeff.len(), release::OEFFENTLICH_LAENGE);
    assert_eq!(
        oeff,
        release::oeffentlich(&geheim).unwrap(),
        "deterministic public key"
    );
    let manifest = br#"{"version":"1.0.0"}"#;
    let sig = release::signieren(&geheim, manifest).unwrap();
    assert_eq!(sig.len(), release::SIGNATUR_LAENGE);
    release::pruefen(&oeff, manifest, &sig).unwrap();

    // Changed manifest.
    assert!(release::pruefen(&oeff, br#"{"version":"1.0.1"}"#, &sig).is_err());
    // Either half of the signature changed.
    for stelle in [0, 70] {
        let mut s = sig.clone();
        s[stelle] ^= 1;
        assert!(release::pruefen(&oeff, manifest, &s).is_err());
    }
    // Other key.
    let fremd = release::oeffentlich(&release::neu().unwrap()).unwrap();
    assert!(release::pruefen(&fremd, manifest, &sig).is_err());
    // Mixed halves: Ed25519 of the right key, ML-DSA of another key.
    let anderer = release::neu().unwrap();
    let sig2 = release::signieren(&anderer, manifest).unwrap();
    let gemischt = [&sig[..64], &sig2[64..]].concat();
    assert!(release::pruefen(&oeff, manifest, &gemischt).is_err());
    // Malformed lengths.
    assert!(release::pruefen(&oeff, manifest, &sig[..100]).is_err());
    assert!(release::pruefen(&oeff[..32], manifest, &sig).is_err());
    assert!(release::oeffentlich(&geheim[..32]).is_err());
}
