//! Signed device confirmation (BA-21, D-27).
//!
//! An attested device gets a confirmation: the server's device key (access entry
//! `geraete-signatur` via `CHAT_GERAETE_SCHLUESSEL`, base64 of `ed25519 seed ‖ ml-dsa seed`, the
//! key format of `kern::release`) signs its MLS credential and level. Format and check:
//! `kern::geraetebestaetigung` (the apps pin the public key; `server geraeteschluessel` prints
//! it). Signed once when the device is added and stored in the device record; devices attested
//! before a key was configured are signed at start-up.

use libcrux_ml_dsa::ml_dsa_65 as mldsa;
use rusqlite::{Connection, params};

use crate::attest::Stufe;
use crate::{hash, zufall};

pub const KONTEXT: &[u8] = b"sicherer-chat/geraetebestaetigung/v1";
pub const VERSION: u8 = 1;

/// The server's device key.
pub struct Schluessel {
    ed: [u8; 32],
    ml: [u8; 32],
    oeffentlich: Vec<u8>,
}

impl std::fmt::Debug for Schluessel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Schluessel(..)")
    }
}

impl Drop for Schluessel {
    fn drop(&mut self) {
        self.ed.fill(0);
        self.ml.fill(0);
    }
}

impl Schluessel {
    /// From the 64-byte secret.
    pub fn aus_geheimnis(geheim: &[u8]) -> Result<Self, String> {
        if geheim.len() != 64 {
            return Err("CHAT_GERAETE_SCHLUESSEL: 64 bytes expected".into());
        }
        let mut ed = [0u8; 32];
        let mut ml = [0u8; 32];
        ed.copy_from_slice(&geheim[..32]);
        ml.copy_from_slice(&geheim[32..]);
        let mut ed_pk = [0u8; 32];
        libcrux_ed25519::secret_to_public(&mut ed_pk, &ed);
        let paar = mldsa::generate_key_pair(ml);
        let oeffentlich = [&ed_pk[..], paar.verification_key.as_slice()].concat();
        Ok(Self {
            ed,
            ml,
            oeffentlich,
        })
    }

    /// Public key (`ed25519 ‖ ml-dsa-65`, 1984 bytes).
    pub fn oeffentlich(&self) -> &[u8] {
        &self.oeffentlich
    }

    /// `version ‖ stufe ‖ ed25519 sig ‖ ml-dsa sig` over `version ‖ stufe ‖ SHA-256(credential)`.
    pub fn signieren(&self, credential: &[u8], stufe: Stufe) -> Option<Vec<u8>> {
        let s = match stufe {
            Stufe::Geprueft => 1,
            Stufe::Warnung => 2,
        };
        let kopf = [VERSION, s];
        let daten = [KONTEXT, &kopf[..], &hash(credential)].concat();
        let sig_ed = libcrux_ed25519::sign(&daten, &self.ed).ok()?;
        let paar = mldsa::generate_key_pair(self.ml);
        let sig_ml = mldsa::sign(&paar.signing_key, &daten, KONTEXT, zufall::<32>()).ok()?;
        Some([&kopf[..], &sig_ed[..], sig_ml.as_slice()].concat())
    }
}

/// Confirmation for a new device record (`None` without level or key).
pub fn fuer(s: Option<&Schluessel>, credential: &[u8], stufe: Option<Stufe>) -> Option<Vec<u8>> {
    s?.signieren(credential, stufe?)
}

/// Signs attested devices that have no confirmation yet (key configured later).
pub fn nachtragen(conn: &Connection, s: &Schluessel) -> rusqlite::Result<usize> {
    let offen: Vec<(i64, Vec<u8>, String)> = conn
        .prepare(
            "SELECT id, credential, stufe FROM geraete
             WHERE stufe IS NOT NULL AND bestaetigung IS NULL",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    let mut n = 0;
    for (id, credential, stufe) in offen {
        if let Some(b) = Stufe::lesen(&stufe).and_then(|st| s.signieren(&credential, st)) {
            n += conn.execute(
                "UPDATE geraete SET bestaetigung = ?1 WHERE id = ?2",
                params![b, id],
            )?;
        }
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kern_prueft_server_bestaetigung() {
        let geheim = zufall::<64>();
        let s = Schluessel::aus_geheimnis(&geheim).unwrap();
        assert_eq!(
            s.oeffentlich(),
            kern::release::oeffentlich(&geheim).unwrap().as_slice()
        );
        let b = s.signieren(b"ausweis", Stufe::Geprueft).unwrap();
        assert_eq!(
            kern::geraetebestaetigung::pruefen(s.oeffentlich(), b"ausweis", &b).unwrap(),
            kern::geraetebestaetigung::Stufe::App
        );
        let w = s.signieren(b"ausweis", Stufe::Warnung).unwrap();
        assert_eq!(
            kern::geraetebestaetigung::pruefen(s.oeffentlich(), b"ausweis", &w).unwrap(),
            kern::geraetebestaetigung::Stufe::Warnung
        );
        assert!(kern::geraetebestaetigung::pruefen(s.oeffentlich(), b"anders", &b).is_err());
        assert!(Schluessel::aus_geheimnis(&[0; 32]).is_err());
    }
}
