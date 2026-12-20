//! Application messages: padded payload as MLS PrivateMessage, authenticated data = own
//! version byte (checked in `Gruppe::verarbeiten`, unknown versions are rejected).
//! Late and out-of-order delivery is covered by the group's sender-ratchet tolerance and
//! `MAX_VERGANGENE_EPOCHEN` (see `gruppe`).

use openmls::prelude::MlsMessageBodyOut;

use crate::anbieter::{Anbieter, VERSION};
use crate::fehler::{Ergebnis, Fehler, krypto};
use crate::gruppe::{Eingang, Gruppe, draht};
use crate::identitaet::Geraet;
use crate::polster::{entpolstern, polstern};

/// Incoming message after decryption.
#[derive(Debug, PartialEq, Eq)]
pub enum Empfangen {
    /// Application payload without padding, with the sender's leaf index.
    Nachricht { daten: Vec<u8>, absender: u32 },
    /// Group operation (proposal or commit).
    Gruppe(Eingang),
}

/// Whether `bytes` is an MLS application message (content type from the clear header, nothing
/// decrypted). The ephemeral relay path of the clients (AE-23) accepts nothing else, so no
/// proposal or commit reaches only the online members.
pub fn ist_anwendung(bytes: &[u8]) -> bool {
    use openmls::prelude::tls_codec::DeserializeBytes as _;
    use openmls::prelude::{ContentType, MlsMessageIn};
    MlsMessageIn::tls_deserialize_exact_bytes(bytes)
        .ok()
        .and_then(|m| m.try_into_protocol_message().ok())
        .is_some_and(|m| m.content_type() == ContentType::Application)
}

/// Encrypts `daten` for the group (padded PrivateMessage).
pub fn senden(gruppe: &mut Gruppe, a: &Anbieter, g: &Geraet, daten: &[u8]) -> Ergebnis<Vec<u8>> {
    senden_mit_version(gruppe, a, g, VERSION, daten)
}

/// Like [`senden`] with an arbitrary version byte; tests use it for the version check.
#[doc(hidden)]
pub fn senden_mit_version(
    gruppe: &mut Gruppe,
    a: &Anbieter,
    g: &Geraet,
    version: u8,
    daten: &[u8],
) -> Ergebnis<Vec<u8>> {
    let rahmen = polstern(daten)?;
    let mls = gruppe.mls_mut();
    mls.set_aad(vec![version]);
    let m = mls
        .create_message(a, g, &rahmen)
        .map_err(krypto("encrypt"))?;
    if !matches!(m.body(), MlsMessageBodyOut::PrivateMessage(_)) {
        return Err(Fehler::Regel("not a PrivateMessage"));
    }
    draht(&m)
}

/// Decrypts and unpads one incoming message; `ist_commit` = the server's commit flag.
pub fn empfangen(
    gruppe: &mut Gruppe,
    a: &Anbieter,
    bytes: &[u8],
    ist_commit: bool,
) -> Ergebnis<Empfangen> {
    Ok(match gruppe.verarbeiten(a, bytes, ist_commit)? {
        Eingang::Anwendung { daten, absender } => Empfangen::Nachricht {
            daten: entpolstern(&daten)?,
            absender,
        },
        e => Empfangen::Gruppe(e),
    })
}
