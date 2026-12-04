//! Group mailbox and delivery token, both from the MLS exporter of the current epoch. The
//! server only knows the mailbox id and the hash of the token; any member can deposit
//! (without sender identity) by presenting the token, nobody else can.

use openmls::prelude::{HashType, OpenMlsCrypto as _, OpenMlsProvider as _};
use zeroize::Zeroizing;

use crate::anbieter::Anbieter;
use crate::fehler::{Ergebnis, Fehler, krypto};
use crate::gruppe::Gruppe;

const LABEL_POSTFACH: &str = "sicherer-chat postfach v1";
const LABEL_TOKEN: &str = "sicherer-chat zustellung v1";
const KONTEXT_HASH: &[u8] = b"sicherer-chat/token/v1";

/// Mailbox of a group in one epoch.
pub struct Postfach {
    pub epoche: u64,
    pub id: [u8; 32],
    /// Secret delivery token (sent by depositors, never stored by the server).
    pub token: Zeroizing<[u8; 32]>,
}

fn exportieren(g: &Gruppe, a: &Anbieter, label: &str) -> Ergebnis<[u8; 32]> {
    let s = g
        .mls()
        .export_secret(a.crypto(), label, g.id(), 32)
        .map_err(krypto("exporter"))?;
    s.as_ref()
        .try_into()
        .map_err(|_| Fehler::Format("exporter length"))
}

/// Mailbox id and delivery token of the group's current epoch.
pub fn ableiten(g: &Gruppe, a: &Anbieter) -> Ergebnis<Postfach> {
    Ok(Postfach {
        epoche: g.epoche(),
        id: exportieren(g, a, LABEL_POSTFACH)?,
        token: Zeroizing::new(exportieren(g, a, LABEL_TOKEN)?),
    })
}

/// SHA-256 over context and token: what the server stores to check deposits.
/// Delivery token of the epoch the own pending commit leads to.
pub fn token_naechste_epoche(g: &Gruppe, a: &Anbieter) -> Ergebnis<Zeroizing<[u8; 32]>> {
    let staged = g
        .mls()
        .pending_commit()
        .ok_or(Fehler::Regel("no pending commit"))?;
    let s = staged
        .export_secret(a.crypto(), LABEL_TOKEN, g.id(), 32)
        .map_err(krypto("exporter"))?;
    let t: [u8; 32] = s
        .as_ref()
        .try_into()
        .map_err(|_| Fehler::Format("exporter length"))?;
    Ok(Zeroizing::new(t))
}

pub fn token_hash(a: &Anbieter, token: &[u8; 32]) -> Ergebnis<[u8; 32]> {
    let h = a
        .crypto()
        .hash(HashType::Sha2_256, &[KONTEXT_HASH, token].concat())
        .map_err(krypto("sha-256"))?;
    h.as_slice()
        .try_into()
        .map_err(|_| Fehler::Format("hash length"))
}
