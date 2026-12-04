//! Hybrid identities (D-19).
//!
//! An account owns an Ed25519 and an ML-DSA-65 key pair. Each device gets its own Ed25519
//! key (the MLS leaf signature key) and a device credential: a v1 payload carried in an MLS
//! `BasicCredential`, signed by the account with Ed25519 **and** ML-DSA-65. [`pruefen`]
//! accepts a credential only if both signatures verify and the leaf key matches.

use libcrux_ml_dsa::ml_dsa_65 as mldsa;
use openmls::prelude::{
    BasicCredential, Credential, CredentialWithKey, OpenMlsCrypto, OpenMlsRand,
};
use openmls_libcrux_crypto::CryptoProvider;
use openmls_traits::signatures::{Signer, SignerError};
use openmls_traits::types::SignatureScheme;
use tls_codec::{
    DeserializeBytes, Serialize as _, TlsDeserializeBytes, TlsSerialize, TlsSize, VLBytes,
};
use zeroize::Zeroizing;

use crate::fehler::{Ergebnis, Fehler, krypto};

/// Payload version of the device credential.
pub const NACHWEIS_VERSION: u8 = 1;
/// Domain separation for the account signatures over a device payload.
pub const KONTEXT_GERAET: &[u8] = b"sicherer-chat/geraet/v1";
/// Ed25519 public key length.
pub const ED25519_LAENGE: usize = 32;
/// ML-DSA-65 verification key length.
pub const MLDSA_SCHLUESSEL: usize = 1952;
/// ML-DSA-65 signature length.
pub const MLDSA_SIGNATUR: usize = 3309;
/// Maximum username length in bytes.
pub const NAME_MAX: usize = 64;

const EXPORT_VERSION: u8 = 1;

fn krypto_neu() -> Ergebnis<CryptoProvider> {
    CryptoProvider::new().map_err(krypto("crypto provider"))
}

fn ed25519_neu(k: &CryptoProvider) -> Ergebnis<(Zeroizing<Vec<u8>>, Vec<u8>)> {
    let (privat, oeffentlich) = k
        .signature_key_gen(SignatureScheme::ED25519)
        .map_err(krypto("ed25519 keygen"))?;
    Ok((Zeroizing::new(privat), oeffentlich))
}

fn name_pruefen(name: &str) -> Ergebnis<()> {
    if name.is_empty() || name.len() > NAME_MAX || name.chars().any(char::is_control) {
        return Err(Fehler::Regel("username"));
    }
    Ok(())
}

/// Public identity of an account: what safety numbers are computed over.
#[derive(Debug, Clone, PartialEq, Eq, TlsSerialize, TlsDeserializeBytes, TlsSize)]
pub struct KontoIdentitaet {
    pub ed25519: VLBytes,
    pub mldsa65: VLBytes,
}

/// An account with its secret keys. Secrets are zeroised on drop.
pub struct Konto {
    name: String,
    ed_privat: Zeroizing<Vec<u8>>,
    ed_oeffentlich: Vec<u8>,
    mldsa_saat: Zeroizing<[u8; 32]>,
    mldsa_oeffentlich: Vec<u8>,
}

#[derive(TlsSerialize, TlsDeserializeBytes, TlsSize)]
struct KontoExport {
    version: u8,
    name: VLBytes,
    ed_privat: VLBytes,
    ed_oeffentlich: VLBytes,
    mldsa_saat: [u8; 32],
}

impl Konto {
    /// Creates a new account with fresh Ed25519 and ML-DSA-65 key pairs.
    pub fn neu(name: &str) -> Ergebnis<Self> {
        name_pruefen(name)?;
        let k = krypto_neu()?;
        let (ed_privat, ed_oeffentlich) = ed25519_neu(&k)?;
        let saat = Zeroizing::new(k.random_array::<32>().map_err(krypto("rand"))?);
        Ok(Self::aus_teilen(
            name.into(),
            ed_privat,
            ed_oeffentlich,
            saat,
        ))
    }

    fn aus_teilen(
        name: String,
        ed_privat: Zeroizing<Vec<u8>>,
        ed_oeffentlich: Vec<u8>,
        mldsa_saat: Zeroizing<[u8; 32]>,
    ) -> Self {
        let paar = mldsa::generate_key_pair(*mldsa_saat);
        Self {
            name,
            ed_privat,
            ed_oeffentlich,
            mldsa_saat,
            mldsa_oeffentlich: paar.verification_key.as_slice().to_vec(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Public account identity (Ed25519 + ML-DSA-65).
    pub fn identitaet(&self) -> KontoIdentitaet {
        KontoIdentitaet {
            ed25519: self.ed_oeffentlich.clone().into(),
            mldsa65: self.mldsa_oeffentlich.clone().into(),
        }
    }

    /// Signs a device payload with both account keys.
    fn bestaetigen(&self, inhalt: GeraetInhalt) -> Ergebnis<Geraetenachweis> {
        let k = krypto_neu()?;
        let daten = inhalt.zu_signieren()?;
        let sig_ed25519 = k
            .sign(SignatureScheme::ED25519, &daten, &self.ed_privat)
            .map_err(krypto("ed25519 sign"))?;
        let mut paar = mldsa::generate_key_pair(*self.mldsa_saat);
        let sig_mldsa = mldsa::sign(
            &paar.signing_key,
            &daten,
            KONTEXT_GERAET,
            k.random_array().map_err(krypto("rand"))?,
        );
        zeroize::Zeroize::zeroize(paar.signing_key.as_ref_mut());
        let sig_mldsa = sig_mldsa.map_err(krypto("ml-dsa sign"))?;
        Ok(Geraetenachweis {
            inhalt,
            sig_ed25519: sig_ed25519.into(),
            sig_mldsa: sig_mldsa.as_slice().to_vec().into(),
        })
    }

    /// Serialised account incl. secrets, for the encrypted local store.
    pub fn exportieren(&self) -> Ergebnis<Zeroizing<Vec<u8>>> {
        let e = KontoExport {
            version: EXPORT_VERSION,
            name: self.name.as_bytes().to_vec().into(),
            ed_privat: self.ed_privat.to_vec().into(),
            ed_oeffentlich: self.ed_oeffentlich.clone().into(),
            mldsa_saat: *self.mldsa_saat,
        };
        Ok(Zeroizing::new(e.tls_serialize_detached()?))
    }

    pub fn importieren(bytes: &[u8]) -> Ergebnis<Self> {
        let e = KontoExport::tls_deserialize_exact_bytes(bytes)?;
        if e.version != EXPORT_VERSION {
            return Err(Fehler::Version(e.version));
        }
        let name = String::from_utf8(e.name.as_slice().to_vec())
            .map_err(|_| Fehler::Format("username utf-8"))?;
        name_pruefen(&name)?;
        Ok(Self::aus_teilen(
            name,
            Zeroizing::new(e.ed_privat.as_slice().to_vec()),
            e.ed_oeffentlich.as_slice().to_vec(),
            Zeroizing::new(e.mldsa_saat),
        ))
    }
}

/// Device credential payload v1 (signed part).
#[derive(Debug, Clone, PartialEq, Eq, TlsSerialize, TlsDeserializeBytes, TlsSize)]
pub struct GeraetInhalt {
    pub version: u8,
    pub benutzername: VLBytes,
    pub geraet_id: [u8; 16],
    pub geraet_ed25519: VLBytes,
    pub konto: KontoIdentitaet,
}

impl GeraetInhalt {
    fn zu_signieren(&self) -> Ergebnis<Vec<u8>> {
        let mut d = KONTEXT_GERAET.to_vec();
        d.extend(self.tls_serialize_detached()?);
        Ok(d)
    }

    pub fn benutzername(&self) -> &[u8] {
        self.benutzername.as_slice()
    }
}

/// Device credential: payload plus Ed25519 and ML-DSA-65 account signatures.
#[derive(Debug, Clone, PartialEq, Eq, TlsSerialize, TlsDeserializeBytes, TlsSize)]
pub struct Geraetenachweis {
    pub inhalt: GeraetInhalt,
    pub sig_ed25519: VLBytes,
    pub sig_mldsa: VLBytes,
}

impl Geraetenachweis {
    /// Encoding carried as `BasicCredential` identity.
    pub fn kodieren(&self) -> Ergebnis<Vec<u8>> {
        Ok(self.tls_serialize_detached()?)
    }

    pub fn credential(&self) -> Ergebnis<Credential> {
        Ok(BasicCredential::new(self.kodieren()?).into())
    }
}

/// Verifies a device credential: version, lengths, account Ed25519 signature, account
/// ML-DSA-65 co-signature and – if given – that `leaf_schluessel` is the device key.
pub fn pruefen(
    credential: &Credential,
    leaf_schluessel: Option<&[u8]>,
) -> Ergebnis<Geraetenachweis> {
    let basis = BasicCredential::try_from(credential.clone())
        .map_err(|_| Fehler::Regel("credential type"))?;
    let n = Geraetenachweis::tls_deserialize_exact_bytes(basis.identity())?;
    let i = &n.inhalt;
    if i.version != NACHWEIS_VERSION {
        return Err(Fehler::Version(i.version));
    }
    if i.geraet_ed25519.as_slice().len() != ED25519_LAENGE
        || i.konto.ed25519.as_slice().len() != ED25519_LAENGE
        || i.konto.mldsa65.as_slice().len() != MLDSA_SCHLUESSEL
        || n.sig_mldsa.as_slice().len() != MLDSA_SIGNATUR
    {
        return Err(Fehler::Format("key or signature length"));
    }
    let name = core::str::from_utf8(i.benutzername()).map_err(|_| Fehler::Format("utf-8"))?;
    name_pruefen(name)?;
    let daten = i.zu_signieren()?;
    krypto_neu()?
        .verify_signature(
            SignatureScheme::ED25519,
            &daten,
            i.konto.ed25519.as_slice(),
            n.sig_ed25519.as_slice(),
        )
        .map_err(|_| Fehler::Signatur("account ed25519"))?;
    let vk: [u8; MLDSA_SCHLUESSEL] = i.konto.mldsa65.as_slice().try_into().expect("length");
    let sig: [u8; MLDSA_SIGNATUR] = n.sig_mldsa.as_slice().try_into().expect("length");
    mldsa::verify(
        &mldsa::MLDSA65VerificationKey::new(vk),
        &daten,
        KONTEXT_GERAET,
        &mldsa::MLDSA65Signature::new(sig),
    )
    .map_err(|_| Fehler::Signatur("account ml-dsa-65"))?;
    if let Some(s) = leaf_schluessel
        && s != i.geraet_ed25519.as_slice()
    {
        return Err(Fehler::Regel("leaf key differs from device key"));
    }
    Ok(n)
}

/// A device of an account: Ed25519 leaf key and its co-signed credential.
pub struct Geraet {
    nachweis: Geraetenachweis,
    privat: Zeroizing<Vec<u8>>,
    krypto: CryptoProvider,
}

#[derive(TlsSerialize, TlsDeserializeBytes, TlsSize)]
struct GeraetExport {
    version: u8,
    nachweis: Geraetenachweis,
    privat: VLBytes,
}

impl Geraet {
    /// Creates a device with a random id and fresh Ed25519 key, certified by `konto`.
    pub fn neu(konto: &Konto) -> Ergebnis<Self> {
        let k = krypto_neu()?;
        let (privat, oeffentlich) = ed25519_neu(&k)?;
        let inhalt = GeraetInhalt {
            version: NACHWEIS_VERSION,
            benutzername: konto.name.as_bytes().to_vec().into(),
            geraet_id: k.random_array().map_err(krypto("rand"))?,
            geraet_ed25519: oeffentlich.into(),
            konto: konto.identitaet(),
        };
        Ok(Self {
            nachweis: konto.bestaetigen(inhalt)?,
            privat,
            krypto: k,
        })
    }

    pub fn nachweis(&self) -> &Geraetenachweis {
        &self.nachweis
    }

    pub fn id(&self) -> [u8; 16] {
        self.nachweis.inhalt.geraet_id
    }

    /// Credential and leaf signature key for OpenMLS.
    pub fn credential_mit_schluessel(&self) -> Ergebnis<CredentialWithKey> {
        Ok(CredentialWithKey {
            credential: self.nachweis.credential()?,
            signature_key: self.nachweis.inhalt.geraet_ed25519.as_slice().into(),
        })
    }

    pub fn exportieren(&self) -> Ergebnis<Zeroizing<Vec<u8>>> {
        let e = GeraetExport {
            version: EXPORT_VERSION,
            nachweis: self.nachweis.clone(),
            privat: self.privat.to_vec().into(),
        };
        Ok(Zeroizing::new(e.tls_serialize_detached()?))
    }

    pub fn importieren(bytes: &[u8]) -> Ergebnis<Self> {
        let e = GeraetExport::tls_deserialize_exact_bytes(bytes)?;
        if e.version != EXPORT_VERSION {
            return Err(Fehler::Version(e.version));
        }
        let geraet = Self {
            privat: Zeroizing::new(e.privat.as_slice().to_vec()),
            krypto: krypto_neu()?,
            nachweis: e.nachweis,
        };
        pruefen(&geraet.nachweis.credential()?, None)?;
        Ok(geraet)
    }
}

impl Signer for Geraet {
    fn sign(&self, daten: &[u8]) -> Result<Vec<u8>, SignerError> {
        self.krypto
            .sign(SignatureScheme::ED25519, daten, &self.privat)
            .map_err(|_| SignerError::SigningError)
    }

    fn signature_scheme(&self) -> SignatureScheme {
        SignatureScheme::ED25519
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
