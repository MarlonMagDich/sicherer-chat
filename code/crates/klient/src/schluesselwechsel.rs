//! Key change detection (port of `web/src/lib/schluesselwechsel.ts`; R-04). Every leaf of a
//! contact group that is not one of this account's devices must carry the contact's stored
//! account identity; a known device must keep its leaf key. Anything else – another identity, a
//! device not co-signed by the known identity, a changed credential on a known device – sets the
//! contact to „schluessel_geaendert“: the chat is paused until the user acknowledges.
//!
//! Called after joining, when contacts are shown and (BA-19) after every processed commit.

use crate::api::{aus_b64, b64};
use crate::fehler::Ergebnis;
use crate::kontakte::{self, Kontakt, KontaktGeraet, Kontaktzustand};
use crate::sperre::Entsperrt;

/// Checks the group's leaves against the stored contact; stores and returns the result.
pub fn pruefen(e: &mut Entsperrt, kontakt: Kontakt) -> Ergebnis<Kontakt> {
    let selbst = e.kern.identitaet()?;
    let mitglieder = e.kern.mitglieder(&aus_b64(&kontakt.gruppe)?)?;
    let mut neu = kontakt.clone();
    let mut geaendert = false;
    for m in mitglieder.iter().filter(|m| m.identitaet != selbst) {
        let identitaet = b64(&m.identitaet);
        let g = KontaktGeraet::von(m);
        let alt = neu
            .geraete
            .iter()
            .find(|x| x.id == g.id)
            .map(|x| x.schluessel.clone());
        if identitaet != kontakt.identitaet || alt.as_ref().is_some_and(|a| *a != g.schluessel) {
            neu = kontakte::schluessel_geaendert(neu, identitaet);
            geaendert = true;
        } else if alt.is_none() && neu.zustand != Kontaktzustand::SchluesselGeaendert {
            // A further device co-signed by the known identity (multi-device): not a key change,
            // but the user is told (BA-21 T05) – unless it is the first device seen.
            neu.neues_geraet |= !neu.geraete.is_empty();
            neu.geraete.push(g);
            geaendert = true;
        }
    }
    if !geaendert {
        return Ok(kontakt);
    }
    kontakte::speichern(&e.tresor, neu)
}
