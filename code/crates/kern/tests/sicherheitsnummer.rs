//! Safety numbers with fixed test vectors (BA-03 T07).

use kern::identitaet::{Konto, KontoIdentitaet};
use kern::sicherheitsnummer::{QR_LAENGE, berechnen};

fn id(ed: u8, ml: u8) -> KontoIdentitaet {
    KontoIdentitaet {
        ed25519: vec![ed; 32].into(),
        mldsa65: vec![ml; 1952].into(),
    }
}

#[test]
fn testvektoren() {
    let (a, b) = (id(1, 2), id(3, 4));
    let n = berechnen(&a, &b).unwrap();
    assert_eq!(n.ziffern.len(), 60);
    assert_eq!(n.qr.len(), QR_LAENGE);
    assert_eq!(n.ziffern, VEKTOR_ZIFFERN);
    assert_eq!(hex(&n.qr), VEKTOR_QR);
    assert_eq!(berechnen(&b, &a).unwrap(), n, "order-independent");
    assert!(n.qr_passt(&n.qr).unwrap());
    assert_eq!(n.bloecke().len(), 12);

    // Changing only the ML-DSA key changes the number.
    let c = berechnen(&a, &id(3, 5)).unwrap();
    assert_ne!(c.ziffern, n.ziffern);
    assert!(!n.qr_passt(&c.qr).unwrap());
    let mut v = n.qr.clone();
    v[0] = 2;
    assert!(n.qr_passt(&v).is_err());
}

#[test]
fn echte_konten() {
    let (a, b) = (Konto::neu("a").unwrap(), Konto::neu("b").unwrap());
    let n = berechnen(&a.identitaet(), &b.identitaet()).unwrap();
    assert!(n.ziffern.bytes().all(|c| c.is_ascii_digit()));
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// Reproduced independently with Python hashlib (BA-03 T07).
const VEKTOR_ZIFFERN: &str = "476353472595407282530372295135931703205853883098314016790230";
const VEKTOR_QR: &str = "01a5267962b2556fdad33aa7b05d777b936564fd8734a20389679ebe9246f6fa5de5a0bffd93a297a76fe5bf24abd88fec0eaa5ebd429ba946cacf9083ec7f0cb6";
