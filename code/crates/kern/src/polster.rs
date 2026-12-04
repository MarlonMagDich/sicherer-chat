//! Padding of application payloads to fixed buckets so ciphertext sizes leak little:
//! 1, 4, 16, 64 KiB, above that multiples of 256 KiB. Frame: `u32` big-endian length,
//! payload, zero bytes up to the bucket size.

use crate::fehler::{Ergebnis, Fehler};

/// Bucket sizes in bytes (frame incl. length prefix).
pub const EIMER: [usize; 4] = [1 << 10, 4 << 10, 16 << 10, 64 << 10];
/// Granularity above the largest bucket.
pub const STUECK: usize = 256 << 10;
/// Largest accepted payload (16 MiB).
pub const MAX_NUTZLAST: usize = 16 << 20;

const PRAEFIX: usize = 4;

/// Padded frame size for a payload of `laenge` bytes.
pub fn groesse(laenge: usize) -> usize {
    let n = laenge + PRAEFIX;
    EIMER
        .iter()
        .copied()
        .find(|e| n <= *e)
        .unwrap_or_else(|| n.div_ceil(STUECK) * STUECK)
}

/// Pads `daten` to its bucket.
pub fn polstern(daten: &[u8]) -> Ergebnis<Vec<u8>> {
    if daten.len() > MAX_NUTZLAST {
        return Err(Fehler::Regel("payload too large"));
    }
    let mut v = Vec::with_capacity(groesse(daten.len()));
    v.extend_from_slice(&(daten.len() as u32).to_be_bytes());
    v.extend_from_slice(daten);
    v.resize(groesse(daten.len()), 0);
    Ok(v)
}

/// Removes the padding; the frame must have exactly a bucket size and zero padding.
pub fn entpolstern(rahmen: &[u8]) -> Ergebnis<Vec<u8>> {
    let kopf: [u8; PRAEFIX] = rahmen
        .get(..PRAEFIX)
        .and_then(|k| k.try_into().ok())
        .ok_or(Fehler::Format("padding frame"))?;
    let laenge = u32::from_be_bytes(kopf) as usize;
    if laenge > MAX_NUTZLAST || rahmen.len() != groesse(laenge) {
        return Err(Fehler::Format("padding size"));
    }
    let (daten, rest) = rahmen[PRAEFIX..].split_at(laenge);
    if rest.iter().any(|b| *b != 0) {
        return Err(Fehler::Format("padding bytes"));
    }
    Ok(daten.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eimer() {
        assert_eq!(groesse(0), 1024);
        assert_eq!(groesse(1020), 1024);
        assert_eq!(groesse(1021), 4096);
        assert_eq!(groesse(65532), 65536);
        assert_eq!(groesse(65533), STUECK);
        assert_eq!(groesse(STUECK), 2 * STUECK);
        for n in [0, 1, 1020, 1021, 70_000, 600_000] {
            let d = vec![7u8; n];
            let p = polstern(&d).unwrap();
            assert_eq!(p.len(), groesse(n));
            assert_eq!(entpolstern(&p).unwrap(), d);
        }
        let mut p = polstern(b"hallo").unwrap();
        p[100] = 1;
        assert!(entpolstern(&p).is_err());
        assert!(entpolstern(&p[..512]).is_err());
        assert!(polstern(&vec![0; MAX_NUTZLAST + 1]).is_err());
    }
}
