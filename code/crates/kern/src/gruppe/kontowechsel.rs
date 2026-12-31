//! Account changes of a commit (AE-29): who added whom, who left, who was removed. Computed from
//! the checked staged commit before its merge, in accounts and not in devices.

use openmls::prelude::*;
use tls_codec::Serialize as _;

use crate::fehler::Ergebnis;
use crate::gruppeninfo::konto_an;
use crate::identitaet::{Geraetenachweis, pruefen as nachweis_pruefen};

/// An account as named by its co-signed credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kontoangabe {
    /// Account identity (TLS).
    pub identitaet: Vec<u8>,
    pub benutzername: String,
}

impl Kontoangabe {
    fn von(n: &Geraetenachweis) -> Ergebnis<Self> {
        Ok(Self {
            identitaet: n.inhalt.konto.tls_serialize_detached()?,
            benutzername: String::from_utf8_lossy(n.inhalt.benutzername()).into(),
        })
    }
}

/// Accounts that joined or went with one commit. Added or removed devices of an account that is
/// a member before and after, updates and group-info changes leave all lists empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kontowechsel {
    /// Account that signed the commit.
    pub durch: Kontoangabe,
    pub hinzugefuegt: Vec<Kontoangabe>,
    /// Went by their own Remove proposals; `durch` only committed them.
    pub verlassen: Vec<Kontoangabe>,
    pub entfernt: Vec<Kontoangabe>,
}

impl Kontowechsel {
    pub fn ist_leer(&self) -> bool {
        self.hinzugefuegt.is_empty() && self.verlassen.is_empty() && self.entfernt.is_empty()
    }
}

/// `mls` is still in the epoch before `c`; `c` passed the credential and policy checks.
pub(super) fn aus_commit(
    mls: &MlsGroup,
    committer: LeafNodeIndex,
    c: &StagedCommit,
) -> Ergebnis<Kontowechsel> {
    let mut vorher = Vec::new();
    for m in mls.members() {
        let k = Kontoangabe::von(&nachweis_pruefen(&m.credential, None)?)?;
        vorher.push((m.index, k));
    }
    // Removed leaf → whether its own account proposed that.
    let mut weg: Vec<(LeafNodeIndex, bool)> = Vec::new();
    for q in c.remove_proposals() {
        let blatt = q.remove_proposal().removed();
        let selbst = match q.sender() {
            Sender::Member(i) => konto_an(mls, *i)? == konto_an(mls, blatt)?,
            _ => false,
        };
        weg.push((blatt, selbst));
    }
    let mut dazu: Vec<Kontoangabe> = Vec::new();
    for q in c.add_proposals() {
        let cred = q.add_proposal().key_package().leaf_node().credential();
        let k = Kontoangabe::von(&nachweis_pruefen(cred, None)?)?;
        if !dazu.contains(&k) {
            dazu.push(k);
        }
    }
    let bleibt = |k: &Kontoangabe| {
        dazu.contains(k)
            || vorher
                .iter()
                .any(|(i, x)| x == k && !weg.iter().any(|(w, _)| w == i))
    };
    let (mut verlassen, mut entfernt) = (Vec::new(), Vec::new());
    for (i, k) in &vorher {
        if !weg.iter().any(|(w, _)| w == i)
            || bleibt(k)
            || verlassen.contains(k)
            || entfernt.contains(k)
        {
            continue;
        }
        let selbst = weg
            .iter()
            .filter(|(w, _)| vorher.iter().any(|(j, x)| j == w && x == k))
            .all(|(_, s)| *s);
        if selbst {
            verlassen.push(k.clone());
        } else {
            entfernt.push(k.clone());
        }
    }
    let mut hinzugefuegt: Vec<Kontoangabe> = dazu
        .iter()
        .filter(|k| !vorher.iter().any(|(_, x)| x == *k))
        .cloned()
        .collect();
    // Same username out and in with one commit: new keys of one person, not a change.
    let neue: Vec<String> = hinzugefuegt
        .iter()
        .map(|k| k.benutzername.clone())
        .collect();
    let gegangen = |n: &String| {
        verlassen
            .iter()
            .chain(&entfernt)
            .any(|k: &Kontoangabe| k.benutzername == *n)
    };
    hinzugefuegt.retain(|k| !gegangen(&k.benutzername));
    verlassen.retain(|k| !neue.contains(&k.benutzername));
    entfernt.retain(|k| !neue.contains(&k.benutzername));
    let durch = Kontoangabe::von(&nachweis_pruefen(
        &mls.member_at(committer)
            .ok_or(crate::fehler::Fehler::Regel("unknown member"))?
            .credential,
        None,
    )?)?;
    Ok(Kontowechsel {
        durch,
        hinzugefuegt,
        verlassen,
        entfernt,
    })
}
