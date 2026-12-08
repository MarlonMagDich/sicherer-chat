//! Server device confirmation (BA-21, D-27).
//!
//! When a device passed App Attest / Play Integrity, the server signs its MLS credential with the
//! server's device key (hybrid Ed25519 + ML-DSA-65, key format of [`crate::release`]). Contacts
//! verify it against the public key pinned in the app, so the server cannot later claim a level
//! for a credential it did not confirm, and a confirmation cannot be moved to another device.
//!
//! ```text
//! version (1) ‖ stufe (1: 1 = app, 2 = warnung) ‖ signature [64 + 3309]
//! signed (context "sicherer-chat/geraetebestaetigung/v1"): version ‖ stufe ‖ SHA-256(credential)
//! ```

use openmls::prelude::{HashType, OpenMlsCrypto as _};
use openmls_libcrux_crypto::CryptoProvider;

use crate::fehler::{Ergebnis, Fehler, krypto};
use crate::release::{SIGNATUR_LAENGE, pruefen_mit, signieren_mit};

pub const KONTEXT: &[u8] = b"sicherer-chat/geraetebestaetigung/v1";
pub const VERSION: u8 = 1;
pub const LAENGE: usize = 2 + SIGNATUR_LAENGE;

/// Confirmed level of a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stufe {
    /// „App (geprüft)“.
    App,
    /// „Gerät mit Warnung“ (root/jailbreak, development build).
    Warnung,
}

impl Stufe {
    fn byte(self) -> u8 {
        match self {
            Stufe::App => 1,
            Stufe::Warnung => 2,
        }
    }
}

fn nachricht(stufe: u8, credential: &[u8]) -> Ergebnis<Vec<u8>> {
    let h = CryptoProvider::new()
        .map_err(krypto("crypto provider"))?
        .hash(HashType::Sha2_256, credential)
        .map_err(krypto("sha-256"))?;
    Ok([&[VERSION, stufe][..], &h].concat())
}

/// Signs a confirmation (server side; here for tests and tooling).
pub fn erstellen(geheim: &[u8], credential: &[u8], stufe: Stufe) -> Ergebnis<Vec<u8>> {
    let sig = signieren_mit(KONTEXT, geheim, &nachricht(stufe.byte(), credential)?)?;
    Ok([&[VERSION, stufe.byte()][..], &sig].concat())
}

/// Verifies `bestaetigung` for `credential` against the server key `oeffentlich`.
pub fn pruefen(oeffentlich: &[u8], credential: &[u8], bestaetigung: &[u8]) -> Ergebnis<Stufe> {
    if bestaetigung.len() != LAENGE || bestaetigung[0] != VERSION {
        return Err(Fehler::Format("device confirmation"));
    }
    let stufe = match bestaetigung[1] {
        1 => Stufe::App,
        2 => Stufe::Warnung,
        _ => return Err(Fehler::Format("device confirmation level")),
    };
    pruefen_mit(
        KONTEXT,
        oeffentlich,
        &nachricht(bestaetigung[1], credential)?,
        &bestaetigung[2..],
    )?;
    Ok(stufe)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::release;

    #[test]
    fn gebunden_an_credential_und_stufe() {
        let g = release::neu().unwrap();
        let o = release::oeffentlich(&g).unwrap();
        let b = erstellen(&g, b"credential-a", Stufe::App).unwrap();
        assert_eq!(pruefen(&o, b"credential-a", &b).unwrap(), Stufe::App);
        // Other device.
        assert!(pruefen(&o, b"credential-b", &b).is_err());
        // Level raised by someone without the key.
        let w = erstellen(&g, b"credential-a", Stufe::Warnung).unwrap();
        assert_eq!(pruefen(&o, b"credential-a", &w).unwrap(), Stufe::Warnung);
        let mut gehoben = w.clone();
        gehoben[1] = 1;
        assert!(pruefen(&o, b"credential-a", &gehoben).is_err());
        // Other key; release signatures are not confirmations.
        let o2 = release::oeffentlich(&release::neu().unwrap()).unwrap();
        assert!(pruefen(&o2, b"credential-a", &b).is_err());
        let r = release::signieren(&g, &nachricht(1, b"credential-a").unwrap()).unwrap();
        assert!(pruefen(&o, b"credential-a", &[&[1, 1][..], &r].concat()).is_err());
        assert!(pruefen(&o, b"credential-a", &b[..10]).is_err());
    }
}
