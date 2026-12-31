//! Relation of this account to a group member (AE-28), by account identity: what the apps offer
//! when a member or the sender of a group message is tapped.

use crate::beziehung::{self, Anfrage};
use crate::fehler::Ergebnis;
use crate::gruppen::liste::Gruppenmitglied;
use crate::kontakte::{self, Kontakt};
use crate::melden;
use crate::sperre::Entsperrt;

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Mitgliedsstand {
    /// This account: no action.
    Selbst,
    /// Blocked: no action.
    Blockiert,
    /// Contact: „Chat öffnen“ (`chat` = its chat id).
    Kontakt { chat: String },
    /// Own request without any answer yet, also after a declined one: „Angefragt“.
    Angefragt { chat: String },
    /// The member has asked: „Anfrage annehmen“ (`anfrage` = id for `anfrage_annehmen`).
    FragtAn { anfrage: String },
    /// Another account named like a contact (PC-01): no action.
    Namensgleich,
    /// „Als Kontakt hinzufügen“.
    Keiner,
}

/// What the relation is derived from, read once for all members.
pub struct Lage {
    kontakte: Vec<Kontakt>,
    anfragen: Vec<Anfrage>,
    /// Blocked account identities.
    blockiert: Vec<String>,
}

impl Lage {
    pub fn laden(e: &Entsperrt) -> Ergebnis<Self> {
        Ok(Self {
            kontakte: kontakte::alle(&e.tresor)?,
            anfragen: beziehung::anfragen(e)?,
            blockiert: melden::blockierte_identitaeten(&e.tresor)?,
        })
    }

    pub fn kontakte(&self) -> &[Kontakt] {
        &self.kontakte
    }

    pub fn von(&self, m: &Gruppenmitglied) -> Mitgliedsstand {
        if m.eigen {
            return Mitgliedsstand::Selbst;
        }
        if self.blockiert.contains(&m.identitaet) {
            return Mitgliedsstand::Blockiert;
        }
        if let Some(k) = self.kontakte.iter().find(|k| k.identitaet == m.identitaet) {
            let chat = k.gruppe.clone();
            return if k.angefragt {
                Mitgliedsstand::Angefragt { chat }
            } else {
                Mitgliedsstand::Kontakt { chat }
            };
        }
        if self.kontakte.iter().any(|k| k.name == m.name) {
            return Mitgliedsstand::Namensgleich;
        }
        if let Some(a) = self.anfragen.iter().find(|a| a.identitaet == m.identitaet) {
            return Mitgliedsstand::FragtAn {
                anfrage: a.gruppe.clone(),
            };
        }
        Mitgliedsstand::Keiner
    }
}
