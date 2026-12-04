//! Argon2id key derivation (RustCrypto `argon2`, RFC 9106) for the passphrase-encrypted
//! local store (BA-05). Parameters are passed in so BA-05 can tune them per device; the
//! lower bounds follow the OWASP minimum (19 MiB, t = 2).

use argon2::{Algorithm, Argon2, Version};
use zeroize::Zeroizing;

use crate::fehler::{Ergebnis, Fehler};

/// Minimum memory in KiB.
pub const MIN_SPEICHER_KIB: u32 = 19 * 1024;
/// Minimum number of passes.
pub const MIN_DURCHLAEUFE: u32 = 2;
/// Minimum salt length.
pub const MIN_SALZ: usize = 16;
/// Recommended default: 64 MiB, 3 passes, 1 lane.
pub const STANDARD: (u32, u32) = (64 * 1024, 3);

/// Derives a 32-byte key with Argon2id (v1.3, one lane).
pub fn argon2id(
    passwort: &[u8],
    salz: &[u8],
    speicher_kib: u32,
    durchlaeufe: u32,
) -> Ergebnis<Zeroizing<[u8; 32]>> {
    if speicher_kib < MIN_SPEICHER_KIB || durchlaeufe < MIN_DURCHLAEUFE || salz.len() < MIN_SALZ {
        return Err(Fehler::Regel("argon2id parameters below minimum"));
    }
    roh(passwort, salz, &[], &[], speicher_kib, durchlaeufe, 1)
}

/// Unchecked Argon2id with secret and associated data (test vectors).
#[doc(hidden)]
pub fn roh(
    passwort: &[u8],
    salz: &[u8],
    geheim: &[u8],
    daten: &[u8],
    speicher_kib: u32,
    durchlaeufe: u32,
    spuren: u32,
) -> Ergebnis<Zeroizing<[u8; 32]>> {
    let params = argon2::ParamsBuilder::new()
        .m_cost(speicher_kib)
        .t_cost(durchlaeufe)
        .p_cost(spuren)
        .data(argon2::AssociatedData::new(daten).map_err(|_| Fehler::Regel("argon2 data"))?)
        .output_len(32)
        .build()
        .map_err(|_| Fehler::Regel("argon2 parameters"))?;
    let a = if geheim.is_empty() {
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
    } else {
        Argon2::new_with_secret(geheim, Algorithm::Argon2id, Version::V0x13, params)
            .map_err(|_| Fehler::Regel("argon2 secret"))?
    };
    let mut aus = Zeroizing::new([0u8; 32]);
    a.hash_password_into(passwort, salz, aus.as_mut())
        .map_err(|_| Fehler::Regel("argon2"))?;
    Ok(aus)
}
