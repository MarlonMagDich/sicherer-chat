//! Proofs for the server: device keys and the hybrid signatures over registration, device
//! linking and login.

use openmls::prelude::{HashType, OpenMlsCrypto as _, OpenMlsProvider as _};
use openmls_traits::signatures::Signer as _;

use super::{SERVER_KONTEXT, Sitzung};
use crate::fehler::{Ergebnis, Fehler};

impl Sitzung {
    /// Keys the server checks for this device: device Ed25519 (MLS leaf key) and account
    /// ML-DSA-65 (server `konto.rs`).
    pub fn serverschluessel(&self) -> (Vec<u8>, Vec<u8>) {
        (
            self.geraet
                .nachweis()
                .inhalt
                .geraet_ed25519
                .as_slice()
                .to_vec(),
            self.konto.identitaet().mldsa65.as_slice().to_vec(),
        )
    }

    /// Hybrid signature over a server message: Ed25519 by the device key, ML-DSA-65 by the
    /// account key with context [`SERVER_KONTEXT`]. Only the two fixed, domain-separated
    /// message forms below are signed, so the leaf key is no general-purpose oracle.
    fn server_signieren(&self, nachricht: &[u8]) -> Ergebnis<(Vec<u8>, Vec<u8>)> {
        let ed = self
            .geraet
            .sign(nachricht)
            .map_err(|_| Fehler::Regel("ed25519 sign"))?;
        Ok((ed, self.konto.mldsa_signieren(SERVER_KONTEXT, nachricht)?))
    }

    /// Registration message: `"sicherer-chat/konto/v1\0" ‖ challenge ‖ inbox ‖
    /// SHA-256(credential) ‖ name` (also the client data of the attestation, BA-21).
    pub fn registrierung_nachricht(
        &self,
        herausforderung: &[u8; 32],
        postfach: &[u8; 32],
        credential: &[u8],
    ) -> Ergebnis<Vec<u8>> {
        let h = self
            .anbieter
            .crypto()
            .hash(HashType::Sha2_256, credential)
            .map_err(|_| Fehler::Regel("sha-256"))?;
        Ok([
            b"sicherer-chat/konto/v1\0".as_slice(),
            herausforderung,
            postfach,
            &h,
            self.benutzername().as_bytes(),
        ]
        .concat())
    }

    /// Registration proof over [`Self::registrierung_nachricht`].
    pub fn registrierung_signieren(
        &self,
        herausforderung: &[u8; 32],
        postfach: &[u8; 32],
        credential: &[u8],
    ) -> Ergebnis<(Vec<u8>, Vec<u8>)> {
        self.server_signieren(&self.registrierung_nachricht(
            herausforderung,
            postfach,
            credential,
        )?)
    }

    /// Message of a newly linked device (server `geraete.rs`): `"sicherer-chat/geraet/v1\0" ‖
    /// challenge ‖ inbox ‖ SHA-256(credential) ‖ ticket` (also the attestation's client data).
    pub fn geraet_nachricht(
        &self,
        herausforderung: &[u8; 32],
        postfach: &[u8; 32],
        credential: &[u8],
        ticket: &[u8; 32],
    ) -> Ergebnis<Vec<u8>> {
        let h = self
            .anbieter
            .crypto()
            .hash(HashType::Sha2_256, credential)
            .map_err(|_| Fehler::Regel("sha-256"))?;
        Ok([
            b"sicherer-chat/geraet/v1\0".as_slice(),
            herausforderung,
            postfach,
            &h,
            ticket,
        ]
        .concat())
    }

    /// Proof of a newly linked device over [`Self::geraet_nachricht`].
    pub fn geraet_signieren(
        &self,
        herausforderung: &[u8; 32],
        postfach: &[u8; 32],
        credential: &[u8],
        ticket: &[u8; 32],
    ) -> Ergebnis<(Vec<u8>, Vec<u8>)> {
        self.server_signieren(&self.geraet_nachricht(
            herausforderung,
            postfach,
            credential,
            ticket,
        )?)
    }

    /// Removal of own device `id` (server `geraete.rs`, BA-21):
    /// `"sicherer-chat/geraet-entfernen/v1\0" ‖ challenge ‖ id (i64 BE)`.
    pub fn geraet_entfernen_signieren(
        &self,
        herausforderung: &[u8; 32],
        id: i64,
    ) -> Ergebnis<(Vec<u8>, Vec<u8>)> {
        self.server_signieren(
            &[
                b"sicherer-chat/geraet-entfernen/v1\0".as_slice(),
                herausforderung,
                &id.to_be_bytes(),
            ]
            .concat(),
        )
    }

    /// Login proof: `"sicherer-chat/anmeldung/v1\0" ‖ challenge`.
    pub fn anmeldung_signieren(&self, herausforderung: &[u8; 32]) -> Ergebnis<(Vec<u8>, Vec<u8>)> {
        self.server_signieren(
            &[b"sicherer-chat/anmeldung/v1\0".as_slice(), herausforderung].concat(),
        )
    }
}
