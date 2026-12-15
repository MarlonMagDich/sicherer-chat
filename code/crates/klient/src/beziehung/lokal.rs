//! Local one-time secrets and pending requests.

use super::*;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Befristet {
    pub(super) wert: String,
    pub(super) bis: u64,
}

/// Pending contact request (the group is already joined locally).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Anfrage {
    pub gruppe: String,
    pub name: String,
    pub identitaet: String,
    pub postfach: Gruppenpostfach,
    pub eingegangen: u64,
}

/// Request as shown under „Anfragen“.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AnfrageAnsicht {
    pub gruppe: String,
    pub name: String,
    pub eingegangen_ms: u64,
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Lokal {
    pub(super) qr: Vec<Befristet>,
    pub(super) codes: Vec<Befristet>,
    pub(super) anfragen: Vec<Anfrage>,
}

pub(super) fn lokal_lesen(e: &Entsperrt) -> Ergebnis<Lokal> {
    let mut l: Lokal = e.tresor.lesen_json(LOKAL)?.unwrap_or_default();
    let jetzt = jetzt_ms();
    l.qr.retain(|q| q.bis > jetzt);
    l.codes.retain(|c| c.bis > jetzt);
    Ok(l)
}

pub(super) fn lokal_schreiben(e: &Entsperrt, l: &Lokal) -> Ergebnis<()> {
    e.tresor.schreiben_json(LOKAL, l)
}

pub fn anfragen(e: &Entsperrt) -> Ergebnis<Vec<Anfrage>> {
    Ok(lokal_lesen(e)?.anfragen)
}
