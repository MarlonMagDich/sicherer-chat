//! Chat partner of a group id (port of the `teilnahme`/`postfachSetzen` override points of
//! `empfangen.ts` and `kontogruppe.ts`): a contact (1:1), a real group or the „Konto-Gruppe“ of
//! the own devices – and where the mailbox token of the current epoch is stored.

use serde_json::{Value, json};

use crate::abgleich;
use crate::fehler::{Ergebnis, KlientFehler};
use crate::gruppen::liste::{self, Gruppeneintrag};
use crate::kontakte::{self, Gruppenpostfach, Kontakt};
use crate::sperre::Entsperrt;

#[derive(Debug, Clone)]
pub enum Partner {
    Kontakt(Kontakt),
    Gruppe(Gruppeneintrag),
    /// The „Konto-Gruppe“ (BA-09).
    Konto,
}

#[derive(Debug, Clone)]
pub struct Teilnahme {
    pub postfach: Gruppenpostfach,
    /// Sending blocked (contact key change, group left).
    pub pausiert: bool,
    pub partner: Partner,
}

impl Teilnahme {
    /// Group mailbox access fields for relay requests.
    pub fn ziel(&self) -> Value {
        json!({ "ziel": "gruppe", "postfach": self.postfach.id, "token": self.postfach.token })
    }

    pub fn ist_konto(&self) -> bool {
        matches!(self.partner, Partner::Konto)
    }

    pub fn ist_kontakt(&self) -> bool {
        matches!(self.partner, Partner::Kontakt(_))
    }
}

pub fn nicht_gefunden() -> KlientFehler {
    KlientFehler::eingabe("Diesen Chat gibt es nicht mehr.")
}

/// Contact, group or Konto-Gruppe behind a group id, if any.
pub fn finden(e: &Entsperrt, gruppe: &str) -> Ergebnis<Option<Teilnahme>> {
    if let Some(kg) = abgleich::stand_lesen(&e.tresor)?.konto_gruppe
        && kg.gruppe == gruppe
        && let Some(p) = kg.postfach
    {
        return Ok(Some(Teilnahme {
            postfach: p,
            pausiert: false,
            partner: Partner::Konto,
        }));
    }
    if let Some(k) = kontakte::zu_gruppe(&e.tresor, gruppe)? {
        return Ok(Some(Teilnahme {
            postfach: k.postfach.clone(),
            pausiert: kontakte::pausiert(&k),
            partner: Partner::Kontakt(k),
        }));
    }
    if let Some(g) = liste::zu_gruppe(&e.tresor, gruppe)? {
        return Ok(Some(Teilnahme {
            postfach: g.postfach.clone(),
            pausiert: g.verlassen.is_some(),
            partner: Partner::Gruppe(g),
        }));
    }
    Ok(None)
}

pub fn teilnahme(e: &Entsperrt, gruppe: &str) -> Ergebnis<Teilnahme> {
    finden(e, gruppe)?.ok_or_else(nicht_gefunden)
}

/// Stores the mailbox token of a new epoch with the chat's contact, group or Konto-Gruppe.
pub fn postfach_setzen(e: &Entsperrt, gruppe: &str, postfach: Gruppenpostfach) -> Ergebnis<()> {
    let mut s = abgleich::stand_lesen(&e.tresor)?;
    if let Some(kg) = s.konto_gruppe.as_mut().filter(|k| k.gruppe == gruppe) {
        kg.postfach = Some(postfach);
        return abgleich::stand_schreiben(&e.tresor, &s);
    }
    if let Some(mut k) = kontakte::zu_gruppe(&e.tresor, gruppe)? {
        k.postfach = postfach;
        kontakte::speichern(&e.tresor, k)?;
    } else if let Some(mut g) = liste::zu_gruppe(&e.tresor, gruppe)? {
        g.postfach = postfach;
        liste::speichern(&e.tresor, g)?;
    }
    Ok(())
}

/// Group ids of every chat: the Konto-Gruppe once joined, contacts (1:1) and groups.
pub fn alle_chats(e: &Entsperrt) -> Ergebnis<Vec<String>> {
    let mut aus = Vec::new();
    if let Some(kg) = abgleich::stand_lesen(&e.tresor)?.konto_gruppe
        && kg.postfach.is_some()
    {
        aus.push(kg.gruppe);
    }
    aus.extend(kontakte::alle(&e.tresor)?.into_iter().map(|k| k.gruppe));
    aus.extend(liste::alle(&e.tresor)?.into_iter().map(|g| g.gruppe));
    Ok(aus)
}

/// Group id of the chat whose mailbox id is `postfach` (relay push `neu`).
pub fn zu_postfach(e: &Entsperrt, postfach: &str) -> Ergebnis<Option<String>> {
    if let Some(k) = kontakte::alle(&e.tresor)?
        .into_iter()
        .find(|k| k.postfach.id == postfach)
    {
        return Ok(Some(k.gruppe));
    }
    if let Some(g) = liste::alle(&e.tresor)?
        .into_iter()
        .find(|g| g.postfach.id == postfach)
    {
        return Ok(Some(g.gruppe));
    }
    Ok(abgleich::stand_lesen(&e.tresor)?
        .konto_gruppe
        .filter(|k| k.postfach_id == postfach)
        .map(|k| k.gruppe))
}
