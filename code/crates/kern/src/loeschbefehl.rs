//! Remote wipe command (BA-19 receiver, BA-21 sender UI; AE-09 3).
//!
//! An own device of the account orders one device to wipe itself. The command is signed with
//! the account keys (only the account owner holds them) and sealed as envelope art
//! [`crate::umschlag::Art::Loeschbefehl`] into the target device's inbox:
//!
//! ```text
//! version (1) ‖ device id [16] ‖ time ms u64 BE ‖ Ed25519 sig [64] ‖ ML-DSA-65 sig [3309]
//! signed: "sicherer-chat/loeschbefehl/v1\0" ‖ version ‖ device id ‖ time
//! ```
//!
//! The receiver accepts it only with valid signatures of its own account and its own device id.
//! A replay is harmless: the target device is gone after the first one. The time is for display
//! and logs; it is not checked (a device may come online months later and must still wipe).

use crate::fehler::{Ergebnis, Fehler};
use crate::identitaet::{self, ED25519_SIGNATUR, Konto, KontoIdentitaet, MLDSA_SIGNATUR};

pub const VERSION: u8 = 1;
pub const KONTEXT: &[u8] = b"sicherer-chat/loeschbefehl/v1\0";
const KOPF: usize = 1 + 16 + 8;
pub const LAENGE: usize = KOPF + ED25519_SIGNATUR + MLDSA_SIGNATUR;

fn kopf(geraet: &[u8; 16], zeit: u64) -> Vec<u8> {
    let mut k = Vec::with_capacity(KOPF);
    k.push(VERSION);
    k.extend_from_slice(geraet);
    k.extend_from_slice(&zeit.to_be_bytes());
    k
}

/// Signs a wipe command for `geraet`.
pub fn erstellen(konto: &Konto, geraet: &[u8; 16], zeit: u64) -> Ergebnis<Vec<u8>> {
    let mut b = kopf(geraet, zeit);
    let (ed, ml) = konto.signieren(KONTEXT, &b)?;
    if ed.len() != ED25519_SIGNATUR || ml.len() != MLDSA_SIGNATUR {
        return Err(Fehler::Format("signature length"));
    }
    b.extend(ed);
    b.extend(ml);
    Ok(b)
}

/// Verifies a command for this device of this account; returns its time.
pub fn pruefen(konto: &KontoIdentitaet, geraet: &[u8; 16], b: &[u8]) -> Ergebnis<u64> {
    if b.len() != LAENGE || b[0] != VERSION {
        return Err(Fehler::Format("wipe command"));
    }
    if &b[1..17] != geraet {
        return Err(Fehler::Regel("wipe command for another device"));
    }
    let zeit = u64::from_be_bytes(b[17..KOPF].try_into().expect("8 bytes"));
    let (ed, ml) = b[KOPF..].split_at(ED25519_SIGNATUR);
    identitaet::hybrid_pruefen(konto, KONTEXT, &b[..KOPF], ed, ml)?;
    Ok(zeit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signiert_und_gebunden() {
        let k = Konto::neu("anna").unwrap();
        let fremd = Konto::neu("anna").unwrap();
        let g = [7u8; 16];
        let b = erstellen(&k, &g, 1234).unwrap();
        assert_eq!(b.len(), LAENGE);
        assert_eq!(pruefen(&k.identitaet(), &g, &b).unwrap(), 1234);
        assert!(pruefen(&k.identitaet(), &[8u8; 16], &b).is_err());
        assert!(pruefen(&fremd.identitaet(), &g, &b).is_err());
        let mut x = b.clone();
        x[20] ^= 1;
        assert!(pruefen(&k.identitaet(), &g, &x).is_err());
        let mut x = b.clone();
        *x.last_mut().unwrap() ^= 1;
        assert!(pruefen(&k.identitaet(), &g, &x).is_err());
        assert!(pruefen(&k.identitaet(), &g, &b[..LAENGE - 1]).is_err());
    }
}
