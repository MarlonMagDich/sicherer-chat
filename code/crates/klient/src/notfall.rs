//! Emergency passphrase (AE-09 1). Filled in T07.

use std::sync::atomic::Ordering;

use crate::Klient;

impl Klient {
    /// Decoy view after the emergency passphrase: lists are empty, actions fail like offline.
    pub(crate) fn ist_attrappe(&self) -> bool {
        self.attrappe.load(Ordering::Relaxed)
    }
}
