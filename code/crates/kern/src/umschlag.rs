//! Envelope v1 for Welcomes and contact requests: HPKE (base mode, X-Wing KEM of suite
//! 0x004E) to a device inbox key. Outside the envelope there is no sender identity, only the
//! version byte, KEM output and ciphertext; the content is padded like messages. Inbox keys
//! are published with a hybrid account signature ([`Postfachausweis`]).

use openmls::prelude::{OpenMlsCrypto, OpenMlsProvider as _, OpenMlsRand as _};
use openmls_traits::types::{HpkeCiphertext, HpkePrivateKey};
use tls_codec::{
    DeserializeBytes, SecretVLBytes, Serialize as _, TlsDeserializeBytes, TlsSerialize, TlsSize,
    VLBytes,
};
use zeroize::Zeroizing;

use crate::anbieter::{Anbieter, SUITE, VERSION};
use crate::fehler::{Ergebnis, Fehler, krypto};
use crate::identitaet::{Konto, KontoIdentitaet, hybrid_pruefen};
use crate::polster::{entpolstern, polstern};

/// Domain separation for the account signature over an inbox key.
pub const KONTEXT_POSTFACH: &[u8] = b"sicherer-chat/postfachschluessel/v1";
const INFO: &[u8] = b"sicherer-chat/umschlag/v1";

/// Content type inside the envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Art {
    Welcome = 1,
    Kontaktanfrage = 2,
    /// Device linking package (BA-09), sealed to the ephemeral key of the linking QR code.
    Kopplung = 3,
    /// User report (BA-14), sealed to the operator's report key ([`meldung_verschliessen`]).
    Meldung = 4,
    /// Account-signed remote wipe command for one device (BA-19, AE-09; `loeschbefehl.rs`).
    Loeschbefehl = 5,
}

impl TryFrom<u8> for Art {
    type Error = Fehler;
    fn try_from(b: u8) -> Ergebnis<Self> {
        match b {
            1 => Ok(Art::Welcome),
            2 => Ok(Art::Kontaktanfrage),
            3 => Ok(Art::Kopplung),
            4 => Ok(Art::Meldung),
            5 => Ok(Art::Loeschbefehl),
            _ => Err(Fehler::Format("envelope content type")),
        }
    }
}

/// X-Wing inbox key pair of a device.
pub struct Postfachschluessel {
    privat: HpkePrivateKey,
    oeffentlich: Vec<u8>,
}

impl Postfachschluessel {
    pub fn neu(a: &Anbieter) -> Ergebnis<Self> {
        let ikm = Zeroizing::new(a.rand().random_vec(32).map_err(krypto("rand"))?);
        let p = a
            .crypto()
            .derive_hpke_keypair(SUITE.hpke_config(), &ikm)
            .map_err(krypto("x-wing keygen"))?;
        Ok(Self {
            privat: p.private,
            oeffentlich: p.public,
        })
    }

    pub fn oeffentlich(&self) -> &[u8] {
        &self.oeffentlich
    }

    /// Signed publication of this key for the key directory.
    pub fn ausweis(&self, konto: &Konto, geraet_id: [u8; 16]) -> Ergebnis<Postfachausweis> {
        let inhalt = AusweisInhalt {
            version: VERSION,
            geraet_id,
            schluessel: self.oeffentlich.clone().into(),
            konto: konto.identitaet(),
        };
        let (ed, ml) = konto.signieren(KONTEXT_POSTFACH, &inhalt.tls_serialize_detached()?)?;
        Ok(Postfachausweis {
            inhalt,
            sig_ed25519: ed.into(),
            sig_mldsa: ml.into(),
        })
    }

    pub fn exportieren(&self) -> Ergebnis<Zeroizing<Vec<u8>>> {
        let v = (
            SecretVLBytes::from(self.privat.to_vec()),
            VLBytes::from(self.oeffentlich.clone()),
        );
        Ok(Zeroizing::new(v.tls_serialize_detached()?))
    }

    pub fn importieren(bytes: &[u8]) -> Ergebnis<Self> {
        let (p, o) = <(SecretVLBytes, VLBytes)>::tls_deserialize_exact_bytes(bytes)?;
        Ok(Self {
            privat: p.as_slice().into(),
            oeffentlich: o.into(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, TlsSerialize, TlsDeserializeBytes, TlsSize)]
pub struct AusweisInhalt {
    pub version: u8,
    pub geraet_id: [u8; 16],
    pub schluessel: VLBytes,
    pub konto: KontoIdentitaet,
}

/// Inbox key with Ed25519 + ML-DSA-65 account signatures.
#[derive(Debug, Clone, PartialEq, Eq, TlsSerialize, TlsDeserializeBytes, TlsSize)]
pub struct Postfachausweis {
    pub inhalt: AusweisInhalt,
    pub sig_ed25519: VLBytes,
    pub sig_mldsa: VLBytes,
}

impl Postfachausweis {
    /// Checks version and both signatures, and that the key belongs to the expected account
    /// (known from the contact's verified credential). Returns the inbox public key.
    pub fn pruefen(&self, konto: &KontoIdentitaet) -> Ergebnis<&[u8]> {
        if self.inhalt.version != VERSION {
            return Err(Fehler::Version(self.inhalt.version));
        }
        if &self.inhalt.konto != konto {
            return Err(Fehler::Regel("inbox key of another account"));
        }
        hybrid_pruefen(
            konto,
            KONTEXT_POSTFACH,
            &self.inhalt.tls_serialize_detached()?,
            self.sig_ed25519.as_slice(),
            self.sig_mldsa.as_slice(),
        )?;
        Ok(self.inhalt.schluessel.as_slice())
    }
}

#[derive(TlsSerialize, TlsDeserializeBytes, TlsSize)]
struct Umschlag {
    version: u8,
    kem_output: VLBytes,
    ciphertext: VLBytes,
}

/// Seals `nutzlast` of type `art` to the inbox key `empfaenger`.
pub fn verschliessen(
    a: &Anbieter,
    empfaenger: &[u8],
    art: Art,
    nutzlast: &[u8],
) -> Ergebnis<Vec<u8>> {
    let mut innen = vec![art as u8];
    innen.extend(polstern(nutzlast)?);
    let c = a
        .crypto()
        .hpke_seal(SUITE.hpke_config(), empfaenger, INFO, &[VERSION], &innen)
        .map_err(krypto("hpke seal"))?;
    let u = Umschlag {
        version: VERSION,
        kem_output: c.kem_output,
        ciphertext: c.ciphertext,
    };
    Ok(u.tls_serialize_detached()?)
}

/// Opens an envelope addressed to `schluessel`.
pub fn oeffnen(
    a: &Anbieter,
    schluessel: &Postfachschluessel,
    bytes: &[u8],
) -> Ergebnis<(Art, Vec<u8>)> {
    let u = Umschlag::tls_deserialize_exact_bytes(bytes)?;
    if u.version != VERSION {
        return Err(Fehler::Version(u.version));
    }
    let c = HpkeCiphertext {
        kem_output: u.kem_output,
        ciphertext: u.ciphertext,
    };
    let innen = Zeroizing::new(
        a.crypto()
            .hpke_open(
                SUITE.hpke_config(),
                &c,
                &schluessel.privat,
                INFO,
                &[VERSION],
            )
            .map_err(|_| Fehler::Signatur("envelope"))?,
    );
    let (art, rest) = innen.split_first().ok_or(Fehler::Format("envelope"))?;
    Ok((Art::try_from(*art)?, entpolstern(rest)?))
}

/// Seals a report to the operator's report key (published in the web build, no certificate).
pub fn meldung_verschliessen(a: &Anbieter, betreiber: &[u8], nutzlast: &[u8]) -> Ergebnis<Vec<u8>> {
    verschliessen(a, betreiber, Art::Meldung, nutzlast)
}

/// Operator side: opens a report with the exported report key pair.
pub fn meldung_oeffnen(a: &Anbieter, schluessel: &[u8], bytes: &[u8]) -> Ergebnis<Vec<u8>> {
    let k = Postfachschluessel::importieren(schluessel)?;
    match oeffnen(a, &k, bytes)? {
        (Art::Meldung, n) => Ok(n),
        _ => Err(Fehler::Format("not a report")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meldung_nur_fuer_den_betreiber() {
        let a = Anbieter::neu().unwrap();
        let betreiber = Postfachschluessel::neu(&a).unwrap();
        let geheim = betreiber.exportieren().unwrap();
        let text = br#"{"v":1,"grund":"Spam"}"#;
        let u = meldung_verschliessen(&a, betreiber.oeffentlich(), text).unwrap();
        assert!(!u.windows(text.len()).any(|w| w == text));
        assert_eq!(meldung_oeffnen(&a, &geheim, &u).unwrap(), text);
        // Another key cannot open it; a Welcome envelope is not a report.
        let fremd = Postfachschluessel::neu(&a).unwrap().exportieren().unwrap();
        assert!(meldung_oeffnen(&a, &fremd, &u).is_err());
        let w = verschliessen(&a, betreiber.oeffentlich(), Art::Welcome, b"x").unwrap();
        assert!(meldung_oeffnen(&a, &geheim, &w).is_err());
        assert!(u.len() <= 80 * 1024);
    }
}
