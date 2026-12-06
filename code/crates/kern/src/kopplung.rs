//! Device linking (BA-09, R-11). A new device links to an existing account by QR code:
//!
//! 1. The new device creates an ephemeral X-Wing key pair, its Ed25519 device key and a random
//!    16-byte channel id, and shows [`Kopplungscode`] as QR code.
//! 2. An existing device scans it, co-signs a credential for the shown device key with the
//!    account keys (Ed25519 + ML-DSA-65) and seals [`Kopplungspaket`] (account identity incl.
//!    secrets, the credential and an opaque sync snapshot) to the ephemeral key (envelope art
//!    [`Art::Kopplung`]); the server relays it on the channel without being able to read it.
//! 3. The new device opens it, checks that the credential carries its own device key and the
//!    transferred account identity, and becomes a full session with a fresh inbox key and
//!    MLS storage. Ephemeral key and channel are single use.
//!
//! The account identity is shared by all devices (safety numbers stay the same); each device
//! has its own leaf key, inbox key and key packages.

use openmls::prelude::{OpenMlsProvider as _, OpenMlsRand as _};
use tls_codec::{
    DeserializeBytes, SecretVLBytes, Serialize as _, TlsDeserializeBytes, TlsSerialize, TlsSize,
    VLBytes,
};
use zeroize::Zeroizing;

use crate::anbieter::{Anbieter, VERSION};
use crate::fehler::{Ergebnis, Fehler, krypto};
use crate::identitaet::{Geraet, Geraetenachweis, Konto};
use crate::sitzung::Sitzung;
use crate::umschlag::{self, Art, Postfachschluessel};

/// QR payload: `u8 version ‖ [16] channel ‖ VLBytes device Ed25519 ‖ VLBytes X-Wing key`.
#[derive(Debug, Clone, PartialEq, Eq, TlsSerialize, TlsDeserializeBytes, TlsSize)]
pub struct Kopplungscode {
    pub version: u8,
    pub kanal: [u8; 16],
    pub geraet_ed25519: VLBytes,
    pub schluessel: VLBytes,
}

/// Sealed content: `u8 version ‖ VLBytes account export ‖ Geraetenachweis ‖ VLBytes data`.
#[derive(TlsSerialize, TlsDeserializeBytes, TlsSize)]
struct Kopplungspaket {
    version: u8,
    konto: SecretVLBytes,
    nachweis: Geraetenachweis,
    daten: VLBytes,
}

/// Pending link on the new device (memory only; lost on reload, then a new QR is shown).
pub struct Kopplung {
    anbieter: Anbieter,
    schluessel: Postfachschluessel,
    kanal: [u8; 16],
    geraet_privat: Zeroizing<Vec<u8>>,
    geraet_oeffentlich: Vec<u8>,
}

impl Kopplung {
    pub fn neu() -> Ergebnis<Self> {
        let anbieter = Anbieter::neu()?;
        let schluessel = Postfachschluessel::neu(&anbieter)?;
        let kanal = anbieter.rand().random_array().map_err(krypto("rand"))?;
        let (geraet_privat, geraet_oeffentlich) = Geraet::schluessel_erzeugen()?;
        Ok(Self {
            anbieter,
            schluessel,
            kanal,
            geraet_privat,
            geraet_oeffentlich,
        })
    }

    pub fn kanal(&self) -> [u8; 16] {
        self.kanal
    }

    /// TLS-encoded [`Kopplungscode`] for the QR code.
    pub fn code(&self) -> Ergebnis<Vec<u8>> {
        let c = Kopplungscode {
            version: VERSION,
            kanal: self.kanal,
            geraet_ed25519: self.geraet_oeffentlich.clone().into(),
            schluessel: self.schluessel.oeffentlich().to_vec().into(),
        };
        Ok(c.tls_serialize_detached()?)
    }

    /// Opens the package from the existing device: the new session and the sync snapshot.
    pub fn abschliessen(self, umschlag: &[u8]) -> Ergebnis<(Sitzung, Zeroizing<Vec<u8>>)> {
        let (art, innen) = umschlag::oeffnen(&self.anbieter, &self.schluessel, umschlag)?;
        let innen = Zeroizing::new(innen);
        if art != Art::Kopplung {
            return Err(Fehler::Format("linking envelope"));
        }
        let p = Kopplungspaket::tls_deserialize_exact_bytes(&innen)?;
        if p.version != VERSION {
            return Err(Fehler::Version(p.version));
        }
        let konto = Konto::importieren(p.konto.as_slice())?;
        let i = &p.nachweis.inhalt;
        if i.geraet_ed25519.as_slice() != self.geraet_oeffentlich.as_slice()
            || i.konto != konto.identitaet()
            || i.benutzername.as_slice() != konto.name().as_bytes()
        {
            return Err(Fehler::Regel("linking credential"));
        }
        let geraet = Geraet::aus_nachweis(p.nachweis, self.geraet_privat)?;
        let postfach = Postfachschluessel::neu(&self.anbieter)?;
        let daten = Zeroizing::new(p.daten.as_slice().to_vec());
        Ok((
            Sitzung::aus_teilen(self.anbieter, konto, geraet, postfach),
            daten,
        ))
    }
}

/// Existing device: co-signs the new device's credential and seals account identity,
/// credential and `daten` to the code's ephemeral key.
pub fn verschliessen(
    anbieter: &Anbieter,
    konto: &Konto,
    code: &[u8],
    daten: &[u8],
) -> Ergebnis<Vec<u8>> {
    let c = Kopplungscode::tls_deserialize_exact_bytes(code)?;
    if c.version != VERSION {
        return Err(Fehler::Version(c.version));
    }
    let nachweis = konto.geraet_bestaetigen(c.geraet_ed25519.as_slice())?;
    let p = Kopplungspaket {
        version: VERSION,
        konto: konto.exportieren()?.as_slice().into(),
        nachweis,
        daten: daten.to_vec().into(),
    };
    let innen = Zeroizing::new(p.tls_serialize_detached()?);
    umschlag::verschliessen(anbieter, c.schluessel.as_slice(), Art::Kopplung, &innen)
}
