//! MLS group lifecycle. Every chat is a group of devices (D-15). Own commits stay pending
//! until the delivery service acknowledges their order ([`Gruppe::bestaetigt`]); on
//! `epoche_veraltet` the client calls [`Gruppe::verworfen`], processes the winning commit and
//! retries. Every credential entering the group (Welcome tree, Add, Update, update path) is
//! checked for the ML-DSA-65 co-signature and the one-username-per-account rule (PA-01).

use openmls::prelude::{
    tls_codec::{DeserializeBytes as _, Serialize as _},
    *,
};

use zeroize::Zeroizing;

use crate::anbieter::{Anbieter, SUITE, VERSION};
use crate::fehler::{Ergebnis, Fehler, krypto};
use crate::gruppeninfo::{self, Gruppeninfo};
use crate::identitaet::{Geraet, Geraetenachweis, pruefen as nachweis_pruefen};
use crate::postfach;
use crate::schluesselpakete::{faehigkeiten, pruefen as paket_pruefen};

mod eingang;
mod kontowechsel;
pub use eingang::Eingang;
pub use kontowechsel::{Kontoangabe, Kontowechsel};

/// Past epochs whose keys are kept for late application messages.
pub const MAX_VERGANGENE_EPOCHEN: usize = 5;
/// Out-of-order tolerance per sender (generations kept behind the newest).
pub const AUSSER_REIHE: u32 = 128;
/// Maximum forward jump within a sender ratchet.
pub const MAX_VORAUS: u32 = 2000;

fn ratsche() -> SenderRatchetConfiguration {
    SenderRatchetConfiguration::new(AUSSER_REIHE, MAX_VORAUS)
}

fn beitritt_konfig() -> MlsGroupJoinConfig {
    MlsGroupJoinConfig::builder()
        .wire_format_policy(PURE_CIPHERTEXT_WIRE_FORMAT_POLICY)
        .use_ratchet_tree_extension(true)
        .max_past_epochs(MAX_VERGANGENE_EPOCHEN)
        .sender_ratchet_configuration(ratsche())
        .build()
}

/// Wire bytes of an outgoing MLS message.
pub(crate) fn draht(m: &MlsMessageOut) -> Ergebnis<Vec<u8>> {
    Ok(m.tls_serialize_detached()?)
}

/// Own commit waiting for the server's ordering ack.
#[derive(Clone)]
pub struct Ausgang {
    /// Commit for the delivery service (epoch [`Ausgang::epoche`]).
    pub commit: Vec<u8>,
    /// Welcome for added devices (to be wrapped in an envelope, see `umschlag`).
    pub welcome: Option<Vec<u8>>,
    /// Epoch the commit was created in (the server orders per epoch).
    pub epoche: u64,
    /// Delivery token of the epoch this commit leads to (`neuer_token` for the server), taken
    /// from the staged commit so it can be registered before the merge.
    pub neuer_token: Zeroizing<[u8; 32]>,
}

impl std::fmt::Debug for Ausgang {
    /// Without the delivery token (PA-08).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ausgang")
            .field("commit", &self.commit.len())
            .field("welcome", &self.welcome.as_ref().map(Vec::len))
            .field("epoche", &self.epoche)
            .finish_non_exhaustive()
    }
}

/// A chat group on one device.
pub struct Gruppe {
    mls: MlsGroup,
}

impl Gruppe {
    /// Creates a group with a random 32-byte id and this device as the only member.
    pub fn erstellen(a: &Anbieter, g: &Geraet) -> Ergebnis<Self> {
        Self::bauen(a, g, None)
    }

    /// Creates a real group (R-06) with name and admin list in the group context.
    pub fn erstellen_mit_info(a: &Anbieter, g: &Geraet, info: &Gruppeninfo) -> Ergebnis<Self> {
        Self::bauen(a, g, Some(info))
    }

    fn bauen(a: &Anbieter, g: &Geraet, info: Option<&Gruppeninfo>) -> Ergebnis<Self> {
        let id: [u8; 32] = a.rand().random_array().map_err(krypto("rand"))?;
        let mut b = MlsGroup::builder();
        if let Some(i) = info {
            b = b.with_group_context_extensions(i.erweiterungen()?);
        }
        let mls = b
            .with_group_id(GroupId::from_slice(&id))
            .ciphersuite(SUITE)
            .with_wire_format_policy(PURE_CIPHERTEXT_WIRE_FORMAT_POLICY)
            .use_ratchet_tree_extension(true)
            .max_past_epochs(MAX_VERGANGENE_EPOCHEN)
            .sender_ratchet_configuration(ratsche())
            .with_capabilities(faehigkeiten())
            .build(a, g, g.credential_mit_schluessel()?)
            .map_err(krypto("create group"))?;
        Ok(Self { mls })
    }

    /// Joins from a Welcome (TLS `MlsMessage`). Rejects the Welcome if the suite differs or
    /// any member credential lacks a valid co-signature.
    pub fn beitreten(a: &Anbieter, welcome: &[u8]) -> Ergebnis<Self> {
        Ok(Self::beitreten_mit_absender(a, welcome)?.0)
    }

    /// [`Gruppe::beitreten`], also returning the leaf index of the member who created the
    /// Welcome (the GroupInfo signer, i.e. the committer of the Add; PA-04).
    pub fn beitreten_mit_absender(a: &Anbieter, welcome: &[u8]) -> Ergebnis<(Self, u32)> {
        let w = match MlsMessageIn::tls_deserialize_exact_bytes(welcome)?.extract() {
            MlsMessageBodyIn::Welcome(w) => w,
            _ => return Err(Fehler::Format("expected Welcome")),
        };
        if w.ciphersuite() != SUITE {
            return Err(Fehler::Regel("ciphersuite"));
        }
        let staged = StagedWelcome::new_from_welcome(a, &beitritt_konfig(), w, None)
            .map_err(krypto("welcome"))?;
        let mut nachweise = Vec::new();
        for m in staged.members() {
            nachweise.push(nachweis_pruefen(&m.credential, Some(&m.signature_key))?);
        }
        // All checks before `into_group`, which stores the group (PA-07).
        if gruppeninfo::namen_einheitlich(nachweise)? > gruppeninfo::MAX_KONTEN {
            return Err(Fehler::Regel("more than 50 accounts"));
        }
        Gruppeninfo::aus(staged.group_context().extensions())?;
        let absender = staged.welcome_sender_index().u32();
        let mls = staged.into_group(a).map_err(krypto("join"))?;
        Ok((Self { mls }, absender))
    }

    /// Loads a group from the provider's storage.
    pub fn laden(a: &Anbieter, id: &[u8]) -> Ergebnis<Option<Self>> {
        Ok(MlsGroup::load(a.storage(), &GroupId::from_slice(id))
            .map_err(krypto("load group"))?
            .map(|mls| Self { mls }))
    }

    pub fn id(&self) -> &[u8] {
        self.mls.group_id().as_slice()
    }

    pub fn epoche(&self) -> u64 {
        self.mls.epoch().as_u64()
    }

    pub fn eigener_index(&self) -> u32 {
        self.mls.own_leaf_index().u32()
    }

    pub fn aktiv(&self) -> bool {
        self.mls.is_active()
    }

    pub fn hat_offenen_commit(&self) -> bool {
        self.mls.pending_commit().is_some()
    }

    /// Members as (leaf index, verified credential).
    pub fn mitglieder(&self) -> Ergebnis<Vec<(u32, Geraetenachweis)>> {
        self.mls
            .members()
            .map(|m| Ok((m.index.u32(), nachweis_pruefen(&m.credential, None)?)))
            .collect()
    }

    pub(crate) fn mls(&self) -> &MlsGroup {
        &self.mls
    }

    pub(crate) fn mls_mut(&mut self) -> &mut MlsGroup {
        self.mls.set_aad(vec![VERSION]);
        &mut self.mls
    }

    /// Name and admins of a real group; `None` for a 1:1 chat.
    pub fn info(&self) -> Ergebnis<Option<Gruppeninfo>> {
        Gruppeninfo::aus(self.mls.extensions())
    }

    /// Whether this device's account is an admin (always false in a 1:1 chat).
    pub fn bin_admin(&self, a: &Anbieter) -> Ergebnis<bool> {
        let Some(i) = self.info()? else {
            return Ok(false);
        };
        let k = gruppeninfo::konto_an(&self.mls, self.mls.own_leaf_index())?;
        Ok(i.ist_admin(&gruppeninfo::konto_hash(a, &k)?))
    }

    /// Rename / change admins (admins only). Pending.
    pub fn info_setzen(
        &mut self,
        a: &Anbieter,
        g: &Geraet,
        info: &Gruppeninfo,
    ) -> Ergebnis<Ausgang> {
        if self.info()?.is_none() {
            return Err(Fehler::Regel("not a group"));
        }
        let e = info.erweiterungen()?;
        let (commit, welcome, _) = self
            .mls_mut()
            .update_group_context_extensions(a, e, g)
            .map_err(krypto("group context extensions"))?;
        self.ausgang(a, commit, welcome)
    }

    /// Leave: Remove proposals for every leaf of this account (own leaf last); another
    /// member commits them ([`Gruppe::vorschlaege_festschreiben`]).
    pub fn verlassen(&mut self, a: &Anbieter, g: &Geraet) -> Ergebnis<Vec<Vec<u8>>> {
        let eigen = self.mls.own_leaf_index();
        let konto = gruppeninfo::konto_an(&self.mls, eigen)?;
        let mut andere = Vec::new();
        for m in self.mls.members() {
            if m.index != eigen && gruppeninfo::konto_an(&self.mls, m.index)? == konto {
                andere.push(m.index);
            }
        }
        let mut aus = Vec::new();
        for i in andere {
            let (m, _) = self
                .mls_mut()
                .propose_remove_member(a, g, i)
                .map_err(krypto("propose remove"))?;
            aus.push(draht(&m)?);
        }
        let m = self.mls_mut().leave_group(a, g).map_err(krypto("leave"))?;
        aus.push(draht(&m)?);
        Ok(aus)
    }

    /// Device leave (wipe, BA-19): a Remove proposal for this device's leaf only; the other
    /// leaves of the account stay. Another member commits it.
    pub fn geraet_verlassen(&mut self, a: &Anbieter, g: &Geraet) -> Ergebnis<Vec<u8>> {
        let m = self.mls_mut().leave_group(a, g).map_err(krypto("leave"))?;
        draht(&m)
    }

    /// Commits the stored proposals (e.g. a member's leave); `None` if there are none or they
    /// would remove this device. Pending.
    pub fn vorschlaege_festschreiben(
        &mut self,
        a: &Anbieter,
        g: &Geraet,
    ) -> Ergebnis<Option<Ausgang>> {
        let eigen = self.mls.own_leaf_index();
        let mut leer = true;
        for q in self.mls.pending_proposals() {
            leer = false;
            if let Proposal::Remove(r) = q.proposal()
                && r.removed() == eigen
            {
                return Ok(None);
            }
        }
        if leer {
            return Ok(None);
        }
        let (commit, welcome, _) = self
            .mls_mut()
            .commit_to_pending_proposals(a, g)
            .map_err(krypto("commit proposals"))?;
        self.ausgang(a, commit, welcome).map(Some)
    }

    /// Wraps an own pending commit after checking the group policy (cleared on violation).
    fn ausgang(
        &mut self,
        a: &Anbieter,
        commit: MlsMessageOut,
        welcome: Option<MlsMessageOut>,
    ) -> Ergebnis<Ausgang> {
        if let Some(c) = self.mls.pending_commit()
            && let Err(e) = gruppeninfo::commit_pruefen(a, &self.mls, self.mls.own_leaf_index(), c)
        {
            self.verworfen(a)?;
            return Err(e);
        }
        Ok(Ausgang {
            neuer_token: postfach::token_naechste_epoche(self, a)?,
            commit: draht(&commit)?,
            welcome: welcome.as_ref().map(draht).transpose()?,
            epoche: self.epoche(),
        })
    }

    /// Adds devices from TLS key packages (validated incl. co-signature). Pending.
    pub fn hinzufuegen(&mut self, a: &Anbieter, g: &Geraet, pakete: &[&[u8]]) -> Ergebnis<Ausgang> {
        let kps = pakete
            .iter()
            .map(|p| paket_pruefen(a, p).map(|g| g.paket))
            .collect::<Ergebnis<Vec<_>>>()?;
        let (commit, welcome, _) = self
            .mls_mut()
            .add_members(a, g, &kps)
            .map_err(krypto("add members"))?;
        self.ausgang(a, commit, Some(welcome))
    }

    /// Removes the devices at the given leaf indices. Pending.
    pub fn entfernen(&mut self, a: &Anbieter, g: &Geraet, leaves: &[u32]) -> Ergebnis<Ausgang> {
        let idx: Vec<_> = leaves.iter().map(|i| LeafNodeIndex::new(*i)).collect();
        let (commit, welcome, _) = self
            .mls_mut()
            .remove_members(a, g, &idx)
            .map_err(krypto("remove members"))?;
        self.ausgang(a, commit, welcome)
    }

    /// Update commit with a fresh leaf key (post-compromise security). Pending.
    pub fn aktualisieren(&mut self, a: &Anbieter, g: &Geraet) -> Ergebnis<Ausgang> {
        let (commit, _, _) = self
            .mls_mut()
            .self_update(a, g, LeafNodeParameters::default())
            .map_err(krypto("self update"))?
            .into_contents();
        self.ausgang(a, commit, None)
    }

    /// ReInit hook for a later suite migration (D-19): proposes moving the group to
    /// `suite` under a fresh id. Committing and the successor group follow in a later BA.
    pub fn reinit_vorschlagen(
        &mut self,
        a: &Anbieter,
        g: &Geraet,
        suite: Ciphersuite,
    ) -> Ergebnis<Vec<u8>> {
        if !gruppeninfo::REINIT_SUITEN.contains(&suite) {
            return Err(Fehler::Regel("suite not allowed"));
        }
        let id: [u8; 32] = a.rand().random_array().map_err(krypto("rand"))?;
        let p = ReInitProposal::new(
            GroupId::from_slice(&id),
            ProtocolVersion::Mls10,
            suite,
            Extensions::empty(),
        );
        let (m, _) = self
            .mls_mut()
            .propose_reinit(a, p, g)
            .map_err(krypto("reinit"))?;
        draht(&m)
    }

    /// Server acked the own pending commit: merge it. Returns its account changes.
    pub fn bestaetigt(&mut self, a: &Anbieter) -> Ergebnis<Kontowechsel> {
        let Some(c) = self.mls.pending_commit() else {
            return Err(Fehler::Regel("no pending commit"));
        };
        let wechsel = kontowechsel::aus_commit(&self.mls, self.mls.own_leaf_index(), c)?;
        self.mls
            .merge_pending_commit(a)
            .map_err(krypto("merge pending"))?;
        Ok(wechsel)
    }

    /// Removes the group's whole MLS state from storage (contact deleted / group left).
    pub fn loeschen(mut self, a: &Anbieter) -> Ergebnis<()> {
        self.mls.delete(a.storage()).map_err(krypto("delete group"))
    }

    /// Server rejected the own commit (`epoche_veraltet`): discard it.
    pub fn verworfen(&mut self, a: &Anbieter) -> Ergebnis<()> {
        self.mls
            .clear_pending_commit(a.storage())
            .map_err(krypto("clear pending"))
    }
}
