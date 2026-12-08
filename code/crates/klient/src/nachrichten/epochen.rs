//! Epoch maintenance (port of `web/src/lib/epochen.ts`; R-05, protocol „Update policy“): each
//! device sends an MLS Update commit after 7 days or 100 own messages, whichever comes first.
//! Forward secrecy comes from the epoch change, post-compromise recovery from the fresh leaf key.
//!
//! Ordering (server `ordnung.rs`): the commit is deposited for its epoch together with the
//! delivery token of the next epoch (`neuer_token`, from the staged commit). Only after the
//! server's ack is it merged (`bestaetigt`); `epoche_veraltet` = lost race → `verworfen`, the
//! winner is processed on the next fetch and the Update is tried again later. If the answer is
//! lost, the commit stays pending ([`super::inhalt::OffenerCommit`]): seeing its exact bytes in
//! the mailbox later means it won; otherwise it is deposited again.

use super::inhalt::Updatezaehler;

/// Update after this long since the own last Update (ms).
pub const UPDATE_NACH_MS: u64 = 7 * 24 * 3_600_000;
/// … or after this many own messages.
pub const UPDATE_NACH_NACHRICHTEN: u64 = 100;

pub fn update_faellig(z: &Updatezaehler, jetzt: u64) -> bool {
    jetzt.saturating_sub(z.zeit) >= UPDATE_NACH_MS || z.nachrichten >= UPDATE_NACH_NACHRICHTEN
}

/// Counter after an own Update.
pub fn update_erfolgt(jetzt: u64) -> Updatezaehler {
    Updatezaehler {
        zeit: jetzt,
        nachrichten: 0,
    }
}

/// Outcome of depositing an own commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Commitausgang {
    Bestaetigt,
    Verloren,
    Offen,
    NichtFaellig,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faellig() {
        assert!(!update_faellig(&update_erfolgt(0), UPDATE_NACH_MS - 1));
        assert!(update_faellig(&update_erfolgt(0), UPDATE_NACH_MS));
        let z = Updatezaehler {
            zeit: 0,
            nachrichten: 100,
        };
        assert!(update_faellig(&z, 0));
    }
}
