//! Account flows (port of `web/src/lib/konto.ts` and `schluessel.ts`): register, unlock, lock,
//! delete, invites, settings, own devices, key package top-up.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use crate::sperre::Sperrzeit;

/// Store record name of the crypto state export.
pub const KERN: &str = "kern";
/// Store record name of [`Kontodaten`].
pub const KONTO: &str = "konto";

/// Account data of this device (record `konto`, encrypted with the store).
#[derive(Clone, Serialize, Deserialize)]
pub struct Kontodaten {
    pub v: u8,
    pub name: String,
    /// Device inbox token (base64url); the server only knows its SHA-256.
    pub postfach_token: Zeroizing<String>,
    #[serde(default)]
    pub einstellungen: Einstellungen,
    /// Codes of invites created on this device, by server id.
    #[serde(default)]
    pub einladungen: BTreeMap<String, Zeroizing<String>>,
}

impl Kontodaten {
    /// Overwrites tokens and invite codes.
    pub fn wischen(&mut self) {
        self.postfach_token.zeroize();
        for c in self.einladungen.values_mut() {
            c.zeroize();
        }
        self.einladungen.clear();
    }
}

/// Settings of this device.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct Einstellungen {
    #[serde(default)]
    pub sperrzeit: Sperrzeit,
    /// Tutorial after registration still to show.
    #[serde(default)]
    pub einfuehrung_offen: bool,
}
