//! MLS key packages: a batch of 100 one-time packages plus one last-resort package per
//! device, 30-day lifetime, capabilities restricted to suite 0x004E and basic credentials.
//! [`pruefen`] is used by clients (and may be used by the key directory) before a package
//! is used for an Add.

use openmls::prelude::{
    Capabilities, CredentialType, ExtensionType, KeyPackage, KeyPackageIn, Lifetime,
    ProtocolVersion, VerifiableCiphersuite,
};
use tls_codec::{DeserializeBytes, Serialize as _};

use crate::anbieter::{Anbieter, SUITE};
use crate::fehler::{Ergebnis, Fehler, krypto};
use crate::identitaet::{Geraet, Geraetenachweis, pruefen as nachweis_pruefen};

/// One-time key packages per batch.
pub const STAPEL: usize = 100;
/// Lifetime of a key package in seconds (30 days).
pub const LEBENSDAUER: u64 = 30 * 24 * 60 * 60;
/// OpenMLS back-dates `not_before` by one hour for clock skew.
const SPIELRAUM: u64 = 60 * 60;

/// Capabilities of every leaf of the chat: only [`SUITE`], basic credentials and the
/// last-resort extension.
pub fn faehigkeiten() -> Capabilities {
    Capabilities::new(
        None,
        Some(&[SUITE]),
        Some(&[
            ExtensionType::LastResort,
            ExtensionType::Unknown(crate::gruppeninfo::GRUPPENINFO),
        ]),
        None,
        Some(&[CredentialType::Basic]),
    )
}

/// A freshly generated batch, TLS-encoded for upload to the key directory.
pub struct Stapel {
    pub einmal: Vec<Vec<u8>>,
    pub letzte_zuflucht: Vec<u8>,
}

fn paket(anbieter: &Anbieter, geraet: &Geraet, letzte_zuflucht: bool) -> Ergebnis<Vec<u8>> {
    let mut b = KeyPackage::builder()
        .key_package_lifetime(Lifetime::new(LEBENSDAUER))
        .leaf_node_capabilities(faehigkeiten());
    if letzte_zuflucht {
        b = b.mark_as_last_resort();
    }
    let p = b
        .build(SUITE, anbieter, geraet, geraet.credential_mit_schluessel()?)
        .map_err(krypto("key package"))?;
    Ok(p.key_package().tls_serialize_detached()?)
}

/// Generates `anzahl` one-time packages (private parts stay in `anbieter`).
pub fn erzeugen(anbieter: &Anbieter, geraet: &Geraet, anzahl: usize) -> Ergebnis<Vec<Vec<u8>>> {
    (0..anzahl)
        .map(|_| paket(anbieter, geraet, false))
        .collect()
}

/// Generates one last-resort package (used when the one-time packages are exhausted).
pub fn letzte_zuflucht(anbieter: &Anbieter, geraet: &Geraet) -> Ergebnis<Vec<u8>> {
    paket(anbieter, geraet, true)
}

/// Generates the full batch: [`STAPEL`] one-time packages plus one last-resort package.
pub fn stapel(anbieter: &Anbieter, geraet: &Geraet) -> Ergebnis<Stapel> {
    Ok(Stapel {
        einmal: erzeugen(anbieter, geraet, STAPEL)?,
        letzte_zuflucht: paket(anbieter, geraet, true)?,
    })
}

/// A validated key package with its verified device credential.
pub struct GeprueftesPaket {
    pub paket: KeyPackage,
    pub nachweis: Geraetenachweis,
}

/// Parses and validates a key package: MLS signature and lifetime (OpenMLS), suite and
/// capabilities, lifetime at most 30 days, credential with Ed25519 + ML-DSA-65 account
/// signatures whose device key is the leaf key.
pub fn pruefen(anbieter: &Anbieter, bytes: &[u8]) -> Ergebnis<GeprueftesPaket> {
    use openmls::prelude::OpenMlsProvider as _;
    let roh = KeyPackageIn::tls_deserialize_exact_bytes(bytes)?;
    let paket = roh
        .validate(anbieter.crypto(), ProtocolVersion::Mls10)
        .map_err(|_| Fehler::Signatur("key package"))?;
    if paket.ciphersuite() != SUITE {
        return Err(Fehler::Regel("ciphersuite"));
    }
    let leaf = paket.leaf_node();
    let suiten = leaf.capabilities().ciphersuites();
    if suiten.len() != 1 || suiten[0] != VerifiableCiphersuite::from(SUITE) {
        return Err(Fehler::Regel("capabilities"));
    }
    let l = paket.life_time();
    if l.not_after().saturating_sub(l.not_before()) > LEBENSDAUER + SPIELRAUM {
        return Err(Fehler::Regel("lifetime"));
    }
    let nachweis = nachweis_pruefen(leaf.credential(), Some(leaf.signature_key().as_slice()))?;
    Ok(GeprueftesPaket { paket, nachweis })
}
