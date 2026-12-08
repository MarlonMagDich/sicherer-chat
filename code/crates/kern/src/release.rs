//! Release signatures for the web build (BA-10, R-14).
//!
//! A release key is hybrid like the account identity: Ed25519 **and** ML-DSA-65, both derived
//! from 32-byte seeds. Secret = `ed25519 seed || ml-dsa seed` (64 bytes), public key =
//! `ed25519 (32) || ml-dsa-65 (1952)`, signature = `ed25519 (64) || ml-dsa-65 (3309)`.
//! Both signatures are over `KONTEXT_RELEASE || manifest`; ML-DSA additionally gets
//! `KONTEXT_RELEASE` as its context string. [`pruefen`] accepts only if both verify.

use libcrux_ml_dsa::ml_dsa_65 as mldsa;
use openmls::prelude::OpenMlsRand;
use openmls_libcrux_crypto::CryptoProvider;
use zeroize::Zeroizing;

use crate::fehler::{Ergebnis, Fehler, krypto};
use crate::identitaet::{ED25519_LAENGE, MLDSA_SCHLUESSEL, MLDSA_SIGNATUR};

/// Domain separation for release manifests.
pub const KONTEXT_RELEASE: &[u8] = b"sicherer-chat/release/v1";
/// Secret key length (two seeds).
pub const GEHEIM_LAENGE: usize = 64;
/// Public key length.
pub const OEFFENTLICH_LAENGE: usize = ED25519_LAENGE + MLDSA_SCHLUESSEL;
/// Signature length.
pub const SIGNATUR_LAENGE: usize = 64 + MLDSA_SIGNATUR;

/// New random release key (secret, 64 bytes).
pub fn neu() -> Ergebnis<Zeroizing<Vec<u8>>> {
    let k = CryptoProvider::new().map_err(krypto("crypto provider"))?;
    let mut geheim = Zeroizing::new(vec![0u8; GEHEIM_LAENGE]);
    for teil in geheim.chunks_mut(32) {
        let saat = Zeroizing::new(k.random_array::<32>().map_err(krypto("rand"))?);
        teil.copy_from_slice(&saat[..]);
    }
    Ok(geheim)
}

type Saat = Zeroizing<[u8; 32]>;

fn teilen(geheim: &[u8]) -> Ergebnis<(Saat, Saat)> {
    if geheim.len() != GEHEIM_LAENGE {
        return Err(Fehler::Format("release key length"));
    }
    let mut ed = Zeroizing::new([0u8; 32]);
    let mut ml = Zeroizing::new([0u8; 32]);
    ed.copy_from_slice(&geheim[..32]);
    ml.copy_from_slice(&geheim[32..]);
    Ok((ed, ml))
}

/// Public key of a release key.
pub fn oeffentlich(geheim: &[u8]) -> Ergebnis<Vec<u8>> {
    let (ed, ml) = teilen(geheim)?;
    let mut ed_pk = [0u8; 32];
    libcrux_ed25519::secret_to_public(&mut ed_pk, &ed);
    let mut paar = mldsa::generate_key_pair(*ml);
    zeroize::Zeroize::zeroize(paar.signing_key.as_ref_mut());
    Ok([&ed_pk[..], paar.verification_key.as_slice()].concat())
}

/// Hybrid signature over a manifest.
pub fn signieren(geheim: &[u8], manifest: &[u8]) -> Ergebnis<Vec<u8>> {
    signieren_mit(KONTEXT_RELEASE, geheim, manifest)
}

/// Hybrid signature with the key format of release keys under another domain `kontext`
/// (server device confirmation, BA-21): both parts over `kontext ‖ nachricht`, ML-DSA also with
/// `kontext` as context string.
pub fn signieren_mit(kontext: &[u8], geheim: &[u8], manifest: &[u8]) -> Ergebnis<Vec<u8>> {
    let (ed, ml) = teilen(geheim)?;
    let k = CryptoProvider::new().map_err(krypto("crypto provider"))?;
    let daten = [kontext, manifest].concat();
    let sig_ed =
        libcrux_ed25519::sign(&daten, &ed).map_err(|_| Fehler::Krypto("ed25519 sign".into()))?;
    let mut paar = mldsa::generate_key_pair(*ml);
    let sig_ml = mldsa::sign(
        &paar.signing_key,
        &daten,
        kontext,
        k.random_array().map_err(krypto("rand"))?,
    );
    zeroize::Zeroize::zeroize(paar.signing_key.as_ref_mut());
    let sig_ml = sig_ml.map_err(krypto("ml-dsa sign"))?;
    Ok([&sig_ed[..], sig_ml.as_slice()].concat())
}

/// Verifies a hybrid release signature: both parts must be valid.
pub fn pruefen(oeffentlich: &[u8], manifest: &[u8], signatur: &[u8]) -> Ergebnis<()> {
    pruefen_mit(KONTEXT_RELEASE, oeffentlich, manifest, signatur)
}

/// [`pruefen`] under another domain `kontext` (see [`signieren_mit`]).
pub fn pruefen_mit(
    kontext: &[u8],
    oeffentlich: &[u8],
    manifest: &[u8],
    signatur: &[u8],
) -> Ergebnis<()> {
    if oeffentlich.len() != OEFFENTLICH_LAENGE {
        return Err(Fehler::Format("release public key length"));
    }
    if signatur.len() != SIGNATUR_LAENGE {
        return Err(Fehler::Format("release signature length"));
    }
    let ed_pk: [u8; 32] = oeffentlich[..32].try_into().expect("length checked");
    let ml_pk: [u8; MLDSA_SCHLUESSEL] = oeffentlich[32..].try_into().expect("length checked");
    let sig_ed: [u8; 64] = signatur[..64].try_into().expect("length checked");
    let sig_ml: [u8; MLDSA_SIGNATUR] = signatur[64..].try_into().expect("length checked");
    let daten = [kontext, manifest].concat();
    libcrux_ed25519::verify(&daten, &ed_pk, &sig_ed)
        .map_err(|_| Fehler::Signatur("release ed25519"))?;
    mldsa::verify(
        &mldsa::MLDSA65VerificationKey::new(ml_pk),
        &daten,
        kontext,
        &mldsa::MLDSA65Signature::new(sig_ml),
    )
    .map_err(|_| Fehler::Signatur("release ml-dsa-65"))
}
