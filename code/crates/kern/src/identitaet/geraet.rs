//! A device of an account: its Ed25519 leaf key and the co-signed credential.

use openmls::prelude::{CredentialWithKey, OpenMlsCrypto, OpenMlsRand};
use openmls_libcrux_crypto::CryptoProvider;
use openmls_traits::signatures::{Signer, SignerError};
use openmls_traits::types::SignatureScheme;
use tls_codec::{
    DeserializeBytes, SecretVLBytes, Serialize as _, TlsDeserializeBytes, TlsSerialize, TlsSize,
};
use zeroize::Zeroizing;

use super::{
    EXPORT_VERSION, GeraetInhalt, Geraetenachweis, Konto, NACHWEIS_VERSION, ed25519_neu,
    krypto_neu, pruefen,
};
use crate::fehler::{Ergebnis, Fehler, krypto};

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
    privat: SecretVLBytes,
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

    /// Fresh Ed25519 device key pair `(private, public)` for a device that is linked to an
    /// existing account (BA-09): the public key goes into the linking QR code.
    pub fn schluessel_erzeugen() -> Ergebnis<(Zeroizing<Vec<u8>>, Vec<u8>)> {
        ed25519_neu(&krypto_neu()?)
    }

    /// Device from a credential co-signed by another device of the account and the private
    /// key generated here; the credential must be valid and carry exactly this key.
    pub fn aus_nachweis(nachweis: Geraetenachweis, privat: Zeroizing<Vec<u8>>) -> Ergebnis<Self> {
        let k = krypto_neu()?;
        let probe = k
            .sign(SignatureScheme::ED25519, b"sicherer-chat/probe", &privat)
            .map_err(krypto("ed25519 sign"))?;
        let oeffentlich = nachweis.inhalt.geraet_ed25519.as_slice();
        pruefen(&nachweis.credential()?, Some(oeffentlich))?;
        k.verify_signature(
            SignatureScheme::ED25519,
            b"sicherer-chat/probe",
            oeffentlich,
            &probe,
        )
        .map_err(|_| Fehler::Regel("device key does not match credential"))?;
        Ok(Self {
            nachweis,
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
