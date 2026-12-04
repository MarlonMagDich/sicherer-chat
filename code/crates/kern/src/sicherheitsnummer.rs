//! Safety number of two accounts: 60 digits (12 blocks of 5) and a QR payload, both over the
//! Ed25519 and ML-DSA-65 account keys of both sides and independent of who computes them.
//!
//! Per account: `f = SHA-512^ITERATIONEN(version ‖ tls(identity))` (iterated like Signal's
//! numeric fingerprints to slow down second-preimage search); the first 30 bytes give six
//! 5-digit blocks (`u40 mod 100000`). The two 30-digit halves are sorted.

use openmls::prelude::{HashType, OpenMlsCrypto as _};
use openmls_libcrux_crypto::CryptoProvider;
use tls_codec::Serialize as _;

use crate::anbieter::VERSION;
use crate::fehler::{Ergebnis, Fehler, krypto};
use crate::identitaet::KontoIdentitaet;

/// Hash iterations per account fingerprint.
pub const ITERATIONEN: usize = 5200;
const KONTEXT: &[u8] = b"sicherer-chat/sicherheitsnummer/v1";
/// QR payload length: version byte + 2 × 32 bytes.
pub const QR_LAENGE: usize = 65;

/// Safety number of a pair of accounts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sicherheitsnummer {
    /// 60 decimal digits.
    pub ziffern: String,
    /// Payload for the QR code.
    pub qr: Vec<u8>,
}

impl Sicherheitsnummer {
    /// 12 blocks of 5 digits for display.
    pub fn bloecke(&self) -> Vec<&str> {
        (0..12).map(|i| &self.ziffern[i * 5..i * 5 + 5]).collect()
    }

    /// Compares a scanned QR payload with this number.
    pub fn qr_passt(&self, gescannt: &[u8]) -> Ergebnis<bool> {
        match gescannt.first() {
            Some(&VERSION) if gescannt.len() == QR_LAENGE => Ok(gescannt == self.qr.as_slice()),
            Some(&VERSION) => Err(Fehler::Format("qr length")),
            Some(v) => Err(Fehler::Version(*v)),
            None => Err(Fehler::Format("qr empty")),
        }
    }
}

fn fingerabdruck(k: &CryptoProvider, id: &KontoIdentitaet) -> Ergebnis<Vec<u8>> {
    let schluessel = id.tls_serialize_detached()?;
    let mut h = [KONTEXT, &[VERSION], &schluessel].concat();
    for _ in 0..ITERATIONEN {
        h.extend_from_slice(&schluessel);
        h = k.hash(HashType::Sha2_512, &h).map_err(krypto("sha-512"))?;
    }
    Ok(h)
}

fn ziffern(f: &[u8]) -> String {
    f[..30]
        .chunks(5)
        .map(|c| {
            let n = c.iter().fold(0u64, |a, b| (a << 8) | u64::from(*b));
            format!("{:05}", n % 100_000)
        })
        .collect()
}

/// Safety number of accounts `a` and `b`; `berechnen(a, b) == berechnen(b, a)`.
pub fn berechnen(a: &KontoIdentitaet, b: &KontoIdentitaet) -> Ergebnis<Sicherheitsnummer> {
    let k = CryptoProvider::new().map_err(krypto("crypto provider"))?;
    let (fa, fb) = (fingerabdruck(&k, a)?, fingerabdruck(&k, b)?);
    let (za, zb) = (ziffern(&fa), ziffern(&fb));
    let (erst, zweit) = if za <= zb { (za, zb) } else { (zb, za) };
    let (q1, q2) = if fa <= fb { (&fa, &fb) } else { (&fb, &fa) };
    let mut qr = vec![VERSION];
    qr.extend_from_slice(&q1[..32]);
    qr.extend_from_slice(&q2[..32]);
    Ok(Sicherheitsnummer {
        ziffern: erst + &zweit,
        qr,
    })
}
