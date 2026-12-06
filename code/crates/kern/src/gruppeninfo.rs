//! Group name and admin roles of a real group (BA-08, R-06) as a private group-context
//! extension, plus the commit policy every member enforces when such an extension exists.
//! 1:1 chats (contact groups, the own-device group) carry no extension and get a minimal
//! policy: only Add, Remove and Update, in commits and as standalone proposals (PA-05).
//!
//! Policy (committer account `C`):
//! - Add: `C` is admin, or the added device belongs to `C` (own new device).
//! - Remove: `C` is admin, or the proposer of the Remove belongs to the removed account (leave).
//! - Group-context extensions, ReInit: admin only; the new info must parse and name ≥ 1 admin;
//!   ReInit only to a suite of [`REINIT_SUITEN`] (no downgrade, PA-05).
//! - Update: always (same-account check in `gruppe`); anything else is rejected.
//! - At most [`MAX_KONTEN`] accounts after the commit.
//!
//! Standalone proposals: only Update, and Remove of a leaf of the proposer's own account.
//!
//! In every group (1:1 too): all leaves of one account carry the same username
//! ([`namen_einheitlich`]); the name in a credential is chosen by its account, so a second
//! device under another member's name would otherwise pose as that member (PA-01).

use openmls::prelude::{tls_codec::Serialize as _, *};
use openmls_traits::types::HashType;
use tls_codec::{TlsDeserializeBytes, TlsSerialize, TlsSize, VLBytes};

use crate::anbieter::{Anbieter, SUITE, VERSION};
use crate::fehler::{Ergebnis, Fehler, krypto};
use crate::identitaet::{Geraetenachweis, KontoIdentitaet, pruefen as nachweis_pruefen};

/// Private-use extension type of the group info.
pub const GRUPPENINFO: u16 = 0xF5C1;
/// Maximum number of accounts in a group (R-06).
pub const MAX_KONTEN: usize = 50;
/// Ciphersuites a group may be re-initialised to (D-19: a later hybrid suite joins here).
pub const REINIT_SUITEN: &[Ciphersuite] = &[SUITE];
/// Maximum group name length in bytes (UTF-8).
pub const MAX_NAME: usize = 256;
const KONTEXT_KONTO: &[u8] = b"sicherer-chat/konto/v1";

/// TLS: `u8 version ‖ VLBytes name ‖ VLBytes admins (concatenated 32-byte account hashes)`.
#[derive(Debug, Clone, PartialEq, Eq, TlsSerialize, TlsDeserializeBytes, TlsSize)]
struct Roh {
    version: u8,
    name: VLBytes,
    admins: VLBytes,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gruppeninfo {
    pub name: String,
    /// `SHA-256("sicherer-chat/konto/v1" ‖ tls(KontoIdentitaet))` of every admin account.
    pub admins: Vec<[u8; 32]>,
}

impl Gruppeninfo {
    pub fn kodieren(&self) -> Ergebnis<Vec<u8>> {
        self.gueltig()?;
        Ok(Roh {
            version: VERSION,
            name: self.name.as_bytes().to_vec().into(),
            admins: self.admins.concat().into(),
        }
        .tls_serialize_detached()?)
    }

    pub fn lesen(b: &[u8]) -> Ergebnis<Self> {
        let r = Roh::tls_deserialize_exact_bytes(b)?;
        if r.version != VERSION {
            return Err(Fehler::Version(r.version));
        }
        let a = r.admins.as_slice();
        if a.len() % 32 != 0 {
            return Err(Fehler::Format("admin list"));
        }
        let i = Self {
            name: String::from_utf8(r.name.as_slice().to_vec())
                .map_err(|_| Fehler::Format("group name"))?,
            admins: a.as_chunks::<32>().0.to_vec(),
        };
        i.gueltig()?;
        Ok(i)
    }

    fn gueltig(&self) -> Ergebnis<()> {
        if self.name.trim().is_empty() || self.name.len() > MAX_NAME {
            return Err(Fehler::Regel("group name"));
        }
        if self.admins.is_empty() || self.admins.len() > MAX_KONTEN {
            return Err(Fehler::Regel("admins"));
        }
        Ok(())
    }

    pub fn ist_admin(&self, konto: &[u8; 32]) -> bool {
        self.admins.contains(konto)
    }

    /// Group-context extensions carrying this info (and requiring support from every member).
    pub fn erweiterungen(&self) -> Ergebnis<Extensions<GroupContext>> {
        Extensions::from_vec(vec![
            Extension::RequiredCapabilities(RequiredCapabilitiesExtension::new(
                &[ExtensionType::Unknown(GRUPPENINFO)],
                &[],
                &[CredentialType::Basic],
            )),
            Extension::Unknown(GRUPPENINFO, UnknownExtension(self.kodieren()?)),
        ])
        .map_err(krypto("group info extensions"))
    }

    /// Info of a group context, if it is a real group.
    pub fn aus(e: &Extensions<GroupContext>) -> Ergebnis<Option<Self>> {
        e.unknown(GRUPPENINFO)
            .map(|u| Self::lesen(&u.0))
            .transpose()
    }
}

/// Account hash used in the admin list.
pub fn konto_hash(a: &Anbieter, k: &KontoIdentitaet) -> Ergebnis<[u8; 32]> {
    a.crypto()
        .hash(
            HashType::Sha2_256,
            &[KONTEXT_KONTO, &k.tls_serialize_detached()?].concat(),
        )
        .map_err(krypto("hash"))?
        .try_into()
        .map_err(|_| Fehler::Format("hash length"))
}

fn konto_von(cred: &Credential) -> Ergebnis<KontoIdentitaet> {
    Ok(nachweis_pruefen(cred, None)?.inhalt.konto)
}

/// Account of the member at `i` (current tree).
pub(crate) fn konto_an(mls: &MlsGroup, i: LeafNodeIndex) -> Ergebnis<KontoIdentitaet> {
    konto_von(
        &mls.member_at(i)
            .ok_or(Fehler::Regel("unknown member"))?
            .credential,
    )
}

/// Fails if two of the given credentials belong to the same account but name different users;
/// returns the number of accounts.
pub(crate) fn namen_einheitlich(
    nachweise: impl IntoIterator<Item = Geraetenachweis>,
) -> Ergebnis<usize> {
    let mut namen: Vec<(KontoIdentitaet, Vec<u8>)> = Vec::new();
    for n in nachweise {
        match namen.iter().find(|(k, _)| *k == n.inhalt.konto) {
            Some((_, name)) if name.as_slice() != n.inhalt.benutzername() => {
                return Err(Fehler::Regel("account with two usernames"));
            }
            Some(_) => {}
            None => namen.push((n.inhalt.konto.clone(), n.inhalt.benutzername().to_vec())),
        }
    }
    Ok(namen.len())
}

/// Username rule for the leaves after a commit: members that stay plus added devices (updated
/// leaves keep account, device and name, see `Gruppe::gleiches_konto`).
fn namen_nach_commit(mls: &MlsGroup, c: &StagedCommit) -> Ergebnis<()> {
    let entfernt: Vec<LeafNodeIndex> = c
        .remove_proposals()
        .map(|r| r.remove_proposal().removed())
        .collect();
    let mut alle = Vec::new();
    for m in mls.members() {
        if !entfernt.contains(&m.index) {
            alle.push(nachweis_pruefen(&m.credential, None)?);
        }
    }
    for q in c.add_proposals() {
        alle.push(nachweis_pruefen(
            q.add_proposal().key_package().leaf_node().credential(),
            None,
        )?);
    }
    namen_einheitlich(alle).map(|_| ())
}

fn sender_index(s: &Sender) -> Ergebnis<LeafNodeIndex> {
    match s {
        Sender::Member(i) => Ok(*i),
        _ => Err(Fehler::Regel("sender is not a member")),
    }
}

/// Minimal policy of a group without group info (1:1 chat): Add, Remove, Update only.
fn eins_zu_eins(p: &Proposal) -> Ergebnis<()> {
    match p {
        Proposal::Add(_) | Proposal::Remove(_) | Proposal::Update(_) => Ok(()),
        _ => Err(Fehler::Regel("proposal not allowed in a 1:1 chat")),
    }
}

/// Checks a standalone proposal (see module docs).
pub(crate) fn vorschlag_pruefen(
    mls: &MlsGroup,
    absender: LeafNodeIndex,
    p: &Proposal,
) -> Ergebnis<()> {
    if Gruppeninfo::aus(mls.extensions())?.is_none() {
        return eins_zu_eins(p);
    }
    match p {
        Proposal::Update(_) => Ok(()),
        Proposal::Remove(r) if konto_an(mls, r.removed())? == konto_an(mls, absender)? => Ok(()),
        _ => Err(Fehler::Regel("proposal not allowed")),
    }
}

/// Checks a staged commit (own or foreign) against the policy (see module docs).
pub(crate) fn commit_pruefen(
    a: &Anbieter,
    mls: &MlsGroup,
    committer: LeafNodeIndex,
    c: &StagedCommit,
) -> Ergebnis<()> {
    namen_nach_commit(mls, c)?;
    let Some(info) = Gruppeninfo::aus(mls.extensions())? else {
        for q in c.queued_proposals() {
            eins_zu_eins(q.proposal())?;
        }
        return Ok(());
    };
    let c_konto = konto_an(mls, committer)?;
    let admin = info.ist_admin(&konto_hash(a, &c_konto)?);
    // Accounts after the commit: leaves that stay + added ones.
    let entfernt: Vec<LeafNodeIndex> = c
        .remove_proposals()
        .map(|r| r.remove_proposal().removed())
        .collect();
    let mut konten: Vec<KontoIdentitaet> = Vec::new();
    for m in mls.members() {
        if !entfernt.contains(&m.index) {
            konten.push(konto_von(&m.credential)?);
        }
    }
    for q in c.queued_proposals() {
        match q.proposal() {
            Proposal::Add(add) => {
                let k = konto_von(add.key_package().leaf_node().credential())?;
                if !admin && k != c_konto {
                    return Err(Fehler::Regel("only admins add members"));
                }
                konten.push(k);
            }
            Proposal::Remove(r) => {
                let vorschlagender = konto_an(mls, sender_index(q.sender())?)?;
                if !admin && konto_an(mls, r.removed())? != vorschlagender {
                    return Err(Fehler::Regel("only admins remove members"));
                }
            }
            Proposal::GroupContextExtensions(e) => {
                if !admin {
                    return Err(Fehler::Regel("only admins change the group"));
                }
                if Gruppeninfo::aus(e.extensions())?.is_none() {
                    return Err(Fehler::Regel("group info missing"));
                }
            }
            Proposal::ReInit(r) if admin && REINIT_SUITEN.contains(&r.ciphersuite()) => {}
            Proposal::Update(_) => {}
            _ => return Err(Fehler::Regel("proposal not allowed")),
        }
    }
    konten.sort_by(|x, y| x.ed25519.as_slice().cmp(y.ed25519.as_slice()));
    konten.dedup();
    if konten.len() > MAX_KONTEN {
        return Err(Fehler::Regel("more than 50 accounts"));
    }
    Ok(())
}
