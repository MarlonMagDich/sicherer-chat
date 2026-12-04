//! Session API used by wasm, self-test and Argon2id (BA-03 T08).

use kern::passwort::{argon2id, roh};
use kern::sitzung::{Sitzung, selbsttest};

#[test]
fn selbsttest_ok() {
    let s = selbsttest().unwrap();
    assert!(s.starts_with("ok: suite 0x004E, epoch 2"), "{s}");
}

#[test]
fn export_mit_gruppen() {
    let mut a = Sitzung::neu("alice").unwrap();
    let id = a.gruppe_erstellen().unwrap();
    let b = Sitzung::importieren(&a.exportieren().unwrap()).unwrap();
    assert_eq!(b.gruppen(), vec![id]);
    assert_eq!(b.benutzername(), "alice");
    assert_eq!(b.identitaet().unwrap(), a.identitaet().unwrap());
    assert!(a.letzte_zuflucht().unwrap().len() > 1000);
}

#[test]
fn paket_info_und_gruppe_loeschen() {
    let mut a = Sitzung::neu("alice").unwrap();
    let b = Sitzung::neu("bert").unwrap();
    let paket = b.schluesselpakete(1).unwrap().remove(0);
    let info = a.paket_info(&paket).unwrap();
    assert_eq!(info.benutzername, "bert");
    assert_eq!(info.geraet_id, b.geraet_id());
    assert_eq!(info.geraet_schluessel.len(), 32);
    assert_eq!(info.identitaet, b.identitaet().unwrap());
    let mut kaputt = paket.clone();
    let n = kaputt.len() - 10;
    kaputt[n] ^= 1;
    assert!(a.paket_info(&kaputt).is_err());

    let id = a.gruppe_erstellen().unwrap();
    a.gruppe_loeschen(&id).unwrap();
    assert!(a.gruppen().is_empty());
    assert!(a.gruppe_loeschen(&id).is_err());
    let c = Sitzung::importieren(&a.exportieren().unwrap()).unwrap();
    assert!(c.gruppen().is_empty());
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn argon2id_rfc9106() {
    // RFC 9106 section 5.3 test vector.
    let t = roh(&[1; 32], &[2; 16], &[3; 8], &[4; 12], 32, 3, 4).unwrap();
    assert_eq!(
        hex(&*t),
        "0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659"
    );
    assert!(argon2id(b"pw", &[0; 16], 1024, 3).is_err());
    assert!(argon2id(b"pw", &[0; 8], 19 * 1024, 2).is_err());
    let k = argon2id(b"geheim", &[7; 16], 19 * 1024, 2).unwrap();
    assert_eq!(*k, *argon2id(b"geheim", &[7; 16], 19 * 1024, 2).unwrap());
}
