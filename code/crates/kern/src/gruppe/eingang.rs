//! Incoming MLS messages of a group: application data, proposals and commits, each checked
//! against the credential rules and the group policy.

use openmls::prelude::{tls_codec::DeserializeBytes as _, *};

use super::{Gruppe, Kontowechsel, kontowechsel};
use crate::anbieter::{Anbieter, VERSION};
use crate::fehler::{Ergebnis, Fehler, krypto};
use crate::gruppeninfo;
use crate::identitaet::{Geraetenachweis, pruefen as nachweis_pruefen};

/// Result of processing an incoming message.
#[derive(Debug, PartialEq, Eq)]
pub enum Eingang {
    /// Application payload (still padded; see `nachricht`).
    Anwendung { daten: Vec<u8>, absender: u32 },
    /// Proposal stored for the next commit.
    Vorschlag,
    /// Commit merged; `entfernt` if this device was removed.
    Commit {
        epoche: u64,
        entfernt: bool,
        wechsel: Kontowechsel,
    },
}

fn leaf_pruefen(leaf: &LeafNode) -> Ergebnis<Geraetenachweis> {
    nachweis_pruefen(leaf.credential(), Some(leaf.signature_key().as_slice()))
}

impl Gruppe {
    /// Processes one incoming MLS message. The authenticated data must be the version byte.
    /// A valid foreign commit replaces an own pending commit (the server ordered it first; the
    /// merge clears ours). An invalid or replayed one is rejected and leaves ours pending.
    /// `ist_commit` is the delivery service's commit flag of the item: it must match the
    /// content type (a commit stored as an application item would move the members but not the
    /// server's epoch; an application message flagged as commit would move only the server).
    pub fn verarbeiten(
        &mut self,
        a: &Anbieter,
        bytes: &[u8],
        ist_commit: bool,
    ) -> Ergebnis<Eingang> {
        let m = MlsMessageIn::tls_deserialize_exact_bytes(bytes)?
            .try_into_protocol_message()
            .map_err(|_| Fehler::Format("not a protocol message"))?;
        if (m.content_type() == ContentType::Commit) != ist_commit {
            return Err(Fehler::Regel("commit flag does not match the content"));
        }
        let p = self
            .mls
            .process_message(a, m)
            .map_err(krypto("process message"))?;
        match p.aad() {
            [VERSION] => {}
            [v] => return Err(Fehler::Version(*v)),
            _ => return Err(Fehler::Format("authenticated data")),
        }
        let absender = match p.sender() {
            Sender::Member(i) => *i,
            _ => return Err(Fehler::Regel("sender is not a member")),
        };
        // A message from a past epoch counts only if its sender is still the same member now
        // (removed members cannot keep writing in their last epoch; leaf indices get reused).
        if matches!(p.content(), ProcessedMessageContent::ApplicationMessage(_))
            && p.epoch() != self.mls.epoch()
            && self.mls.member_at(absender).map(|m| m.credential) != Some(p.credential().clone())
        {
            return Err(Fehler::Regel("sender left the group"));
        }
        match p.into_content() {
            ProcessedMessageContent::ApplicationMessage(m) => Ok(Eingang::Anwendung {
                daten: m.into_bytes(),
                absender: absender.u32(),
            }),
            ProcessedMessageContent::ProposalMessage(q) => {
                if let Proposal::Add(add) = q.proposal() {
                    leaf_pruefen(add.key_package().leaf_node())?;
                }
                if let Proposal::Update(u) = q.proposal() {
                    self.gleiches_konto(absender, u.leaf_node())?;
                }
                gruppeninfo::vorschlag_pruefen(&self.mls, absender, q.proposal())?;
                self.mls
                    .store_pending_proposal(a.storage(), *q)
                    .map_err(krypto("store proposal"))?;
                Ok(Eingang::Vorschlag)
            }
            ProcessedMessageContent::StagedCommitMessage(c) => {
                if let Some(l) = c.update_path_leaf_node() {
                    self.gleiches_konto(absender, l)?;
                }
                for q in c.add_proposals() {
                    leaf_pruefen(q.add_proposal().key_package().leaf_node())?;
                }
                for q in c.update_proposals() {
                    if let Sender::Member(i) = q.sender() {
                        self.gleiches_konto(*i, q.update_proposal().leaf_node())?;
                    }
                }
                gruppeninfo::commit_pruefen(a, &self.mls, absender, &c)?;
                let entfernt = c.self_removed();
                let wechsel = kontowechsel::aus_commit(&self.mls, absender, &c)?;
                self.mls
                    .merge_staged_commit(a, *c)
                    .map_err(krypto("merge commit"))?;
                Ok(Eingang::Commit {
                    epoche: self.epoche(),
                    entfernt,
                    wechsel,
                })
            }
            _ => Err(Fehler::Regel("external proposals are not used")),
        }
    }

    /// A new leaf of member `i` must be co-signed by the same account as the old one and keep
    /// its device id and username (PA-01).
    fn gleiches_konto(&self, i: LeafNodeIndex, neu: &LeafNode) -> Ergebnis<()> {
        let neu = leaf_pruefen(neu)?;
        let alt = self
            .mls
            .member_at(i)
            .ok_or(Fehler::Regel("unknown member"))?;
        let alt = nachweis_pruefen(&alt.credential, None)?;
        if alt.inhalt.konto != neu.inhalt.konto
            || alt.inhalt.geraet_id != neu.inhalt.geraet_id
            || alt.inhalt.benutzername() != neu.inhalt.benutzername()
        {
            return Err(Fehler::Regel("leaf changed account, device or username"));
        }
        Ok(())
    }
}
