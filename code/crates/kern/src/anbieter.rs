//! OpenMLS provider: libcrux crypto + an in-memory key/value store whose whole state can be
//! exported and imported as one blob. The client keeps that blob in its encrypted store
//! (IndexedDB with an Argon2id-derived key, native key store in the apps).

use std::collections::HashMap;

use openmls::prelude::{Ciphersuite, OpenMlsCrypto, OpenMlsProvider};
use openmls_libcrux_crypto::CryptoProvider;
use openmls_memory_storage::MemoryStorage;
use openmls_traits::storage::CURRENT_VERSION;
use tls_codec::{
    DeserializeBytes, SecretVLBytes, Serialize as _, TlsDeserializeBytes, TlsSerialize, TlsSize,
    VLBytes,
};
use zeroize::Zeroizing;

use crate::fehler::{Ergebnis, Fehler, krypto};

/// Ciphersuite of the chat (D-19): X-Wing KEM, AES-256-GCM, SHA-384, Ed25519.
pub const SUITE: Ciphersuite = Ciphersuite::MLS_128_MLKEM768X25519_AES256GCM_SHA384_Ed25519;
/// Numeric id of [`SUITE`].
pub const SUITE_ID: u16 = 0x004E;
/// Own protocol version byte (authenticated data, envelopes, payloads).
pub const VERSION: u8 = 1;

const EXPORT_VERSION: u8 = 1;

/// One storage entry; values hold MLS secrets and are zeroised on drop (`Debug`: key only).
#[derive(TlsSerialize, TlsDeserializeBytes, TlsSize)]
struct Eintrag {
    schluessel: VLBytes,
    wert: SecretVLBytes,
}

impl std::fmt::Debug for Eintrag {
    /// Key only (`Vec<Eintrag>` serialisation needs `Debug`).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Eintrag")
            .field("schluessel", &self.schluessel)
            .finish_non_exhaustive()
    }
}

#[derive(TlsSerialize, TlsDeserializeBytes, TlsSize)]
struct Abbild {
    version: u8,
    speicher_version: u16,
    eintraege: Vec<Eintrag>,
}

/// OpenMLS provider of one device.
pub struct Anbieter {
    krypto: CryptoProvider,
    speicher: MemoryStorage,
}

impl Anbieter {
    /// Empty provider; fails if libcrux does not support [`SUITE`].
    pub fn neu() -> Ergebnis<Self> {
        let k = CryptoProvider::new().map_err(krypto("crypto provider"))?;
        k.supports(SUITE).map_err(krypto("suite 0x004E"))?;
        Ok(Self {
            krypto: k,
            speicher: MemoryStorage::default(),
        })
    }

    /// Number of stored entries (diagnostics, tests).
    pub fn eintraege(&self) -> usize {
        self.speicher.values.read().map(|v| v.len()).unwrap_or(0)
    }

    /// Serialises the complete MLS state (keys, groups, secrets). Sorted by key, so equal
    /// state gives equal bytes. Contains secrets: encrypt before storing.
    pub fn exportieren(&self) -> Ergebnis<Zeroizing<Vec<u8>>> {
        let werte = self
            .speicher
            .values
            .read()
            .map_err(|_| Fehler::Regel("storage lock"))?;
        let mut eintraege: Vec<Eintrag> = werte
            .iter()
            .map(|(k, v)| Eintrag {
                schluessel: k.clone().into(),
                wert: v.as_slice().into(),
            })
            .collect();
        eintraege.sort_by(|a, b| a.schluessel.as_slice().cmp(b.schluessel.as_slice()));
        let abbild = Abbild {
            version: EXPORT_VERSION,
            speicher_version: CURRENT_VERSION,
            eintraege,
        };
        Ok(Zeroizing::new(abbild.tls_serialize_detached()?))
    }

    /// Restores a provider from [`Anbieter::exportieren`].
    pub fn importieren(bytes: &[u8]) -> Ergebnis<Self> {
        let abbild = Abbild::tls_deserialize_exact_bytes(bytes)?;
        if abbild.version != EXPORT_VERSION {
            return Err(Fehler::Version(abbild.version));
        }
        if abbild.speicher_version != CURRENT_VERSION {
            return Err(Fehler::Regel("storage version"));
        }
        let anbieter = Self::neu()?;
        {
            let mut werte = anbieter
                .speicher
                .values
                .write()
                .map_err(|_| Fehler::Regel("storage lock"))?;
            let mut neu: HashMap<Vec<u8>, Vec<u8>> = HashMap::new();
            for e in abbild.eintraege {
                neu.insert(e.schluessel.into(), e.wert.as_slice().to_vec());
            }
            *werte = neu;
        }
        Ok(anbieter)
    }
}

impl OpenMlsProvider for Anbieter {
    type CryptoProvider = CryptoProvider;
    type RandProvider = CryptoProvider;
    type StorageProvider = MemoryStorage;

    fn storage(&self) -> &Self::StorageProvider {
        &self.speicher
    }

    fn crypto(&self) -> &Self::CryptoProvider {
        &self.krypto
    }

    fn rand(&self) -> &Self::RandProvider {
        &self.krypto
    }
}
