//! Relationship setup (port of `web/src/lib/beziehung.ts` and `rahmen.ts`; R-03, R-10). The
//! initiator fetches the other account's key packages, creates a 2-member MLS group (all devices
//! of both accounts as leaves), registers the group mailbox with exporter-derived id and token,
//! and sends the Welcome in an X-Wing envelope:
//!
//! - QR in person and invite code: to every device inbox of the contact (envelope art 1). The
//!   frame carries the one-time QR secret or the code, so the recipient joins automatically
//!   (QR → „verifiziert“ on both sides, code → „unverifiziert“).
//! - Username: into the contact-request mailbox of the account (envelope art 2). The recipient
//!   joins locally to learn the authenticated name and identity and shows it under „Anfragen“.
//!
//! Frame: `u8 version=1 ‖ u8 weg (1 qr, 2 code, 3 name, 4 own device, 5 group) ‖ u8 n ‖
//! secret[n] ‖ Welcome`. Frames 4 and 5 (own devices, groups) are kept in record `wartend` for
//! messaging (BA-19); blocking (BA-14 in the web client) follows there too.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::{Api, aus_b64, b64, feld, feld_b64};
use crate::fehler::{Ergebnis, KlientFehler};
use crate::kontakte::{self, Gruppenpostfach, Kontakt, KontaktGeraet, Kontaktzustand, Weg};
use crate::konto::{self, url_teil};
use crate::nachrichten::{Lauf, chat_laden, gruppenzeilen, kern_und_chat_sichern};
use crate::netz::Methode;
use crate::relais::Relais;
use crate::sperre::Entsperrt;

/// Validity of an own QR secret.
pub const QR_GUELTIG_MS: u64 = 15 * 60_000;
/// Own invite codes are remembered as long as the server keeps them valid.
pub const CODE_GUELTIG_MS: u64 = 24 * 3_600_000;
const LOKAL: &str = "beziehungen";
/// Envelopes for messaging (own-device and group Welcomes), processed from BA-19 on.
/// BA-18 kept own-device/group Welcome envelopes here; migrated once after unlock (BA-19).
pub const WARTEND: &str = "wartend";
const QR_PRAEFIX: &str = "sicherer-chat:kontakt:1:";

pub fn jetzt_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn fehler(text: &str) -> KlientFehler {
    KlientFehler::eingabe(text)
}

mod aufbau;
mod code;
mod eingang;
mod formate;
mod lokal;

pub use aufbau::*;
pub use code::*;
pub use eingang::*;
pub use formate::*;
pub use lokal::*;
