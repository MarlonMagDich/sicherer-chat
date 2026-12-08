//! Native push registration (BA-23/T05, D-22): the app hands the platform token (APNs device
//! token as hex, FCM registration token) to the server with `PUT /api/push {art, ziel}`; one
//! subscription per device. The push itself carries no content, sender or chat id.

use serde_json::json;

use crate::Klient;
use crate::fehler::{Ergebnis, KlientFehler};
use crate::netz::Methode;

/// Push kinds a native app may register.
const ARTEN: [&str; 2] = ["apns", "fcm"];

#[uniffi::export(async_runtime = "tokio")]
impl Klient {
    /// Registers (or replaces) this device's push subscription. `art`: `apns` or `fcm`.
    pub async fn push_setzen(&self, art: String, ziel: String) -> Ergebnis<()> {
        if !ARTEN.contains(&art.as_str()) || ziel.is_empty() || ziel.len() > 4096 {
            return Err(KlientFehler::eingabe("Ungültige Push-Anmeldung."));
        }
        let body = json!({ "art": art, "ziel": ziel });
        crate::nachrichten::mit_lauf!(self, l, {
            l.api
                .mit(l.e, Methode::Put, "/api/push", Some(&body))
                .await
                .map(|_| ())
        })
    }

    /// Push off for this device (notifications switched off in the system settings).
    pub async fn push_aus(&self) -> Ergebnis<()> {
        crate::nachrichten::mit_lauf!(self, l, {
            l.api
                .mit(l.e, Methode::Delete, "/api/push", None)
                .await
                .map(|_| ())
        })
    }
}
