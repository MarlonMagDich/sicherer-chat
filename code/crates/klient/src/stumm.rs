//! Per-chat mute (R-33, AE-21): a muted chat raises no notification on any own device. The set
//! lives in the account data (`Kontodaten::stumm`, encrypted) and travels end to end to the own
//! devices as sync item `stumm:<chat id>` → `{an: true}` (unmuted: `null`, see `abgleich.rs`).
//! Old clients drop the unknown item. The push itself stays content-free: every fetch of a muted
//! chat carries `stumm: true`, so the server stops waking this device for it (AU-30, needed for
//! iOS alerts), and after a wake-up the device decides locally (`Klient::geweckt`, Android).

use serde_json::{Value, json};

use crate::Klient;
use crate::fehler::{Ergebnis, KlientFehler};
use crate::nachrichten::{Lauf, chat_laden, chat_sichern, empfangen, mit_lauf, teilnahme};
use crate::sperre::Entsperrt;
use crate::{konto, kontogruppe};

/// Sync item prefix.
pub const ART: &str = "stumm";

pub fn schluessel(chat: &str) -> String {
    format!("{ART}:{chat}")
}

/// Valid item value (`null`, the unmuted state, is valid for every key).
pub fn wert_gueltig(w: &Value) -> bool {
    w.get("an").and_then(Value::as_bool) == Some(true)
}

pub fn ist_stumm(e: &Entsperrt, chat: &str) -> bool {
    e.daten.stumm.contains(chat)
}

/// Mutes or unmutes a chat here and queues the item for the own devices.
pub fn setzen(l: &mut Lauf<'_>, chat: &str, an: bool) -> Ergebnis<()> {
    if !teilnahme::alle_chats(l.e)?.iter().any(|g| g == chat) {
        return Err(KlientFehler::eingabe("Diesen Chat gibt es nicht mehr."));
    }
    if an {
        l.e.daten.stumm.insert(chat.to_owned());
    } else {
        l.e.daten.stumm.remove(chat);
    }
    konto::speichern(l.e)?;
    let wert = if an {
        json!({ "an": true })
    } else {
        Value::Null
    };
    kontogruppe::eintrag_setzen(l, &schluessel(chat), wert)
}

/// Applies a winning sync item from another own device.
pub fn anwenden(l: &mut Lauf<'_>, chat: &str, w: &Value) -> Ergebnis<()> {
    let an = wert_gueltig(w);
    let geaendert = if an {
        l.e.daten.stumm.insert(chat.to_owned())
    } else {
        l.e.daten.stumm.remove(chat)
    };
    if geaendert {
        l.geaendert.insert(chat.to_owned());
        konto::speichern(l.e)?;
    }
    Ok(())
}

#[uniffi::export(async_runtime = "tokio")]
impl Klient {
    /// Mutes (`an`) or unmutes a chat or group on all own devices. A fetch of the chat right
    /// away tells the server to stop (or resume) waking this device for it (AU-30).
    pub async fn chat_stumm_setzen(&self, gruppe: String, an: bool) -> Ergebnis<()> {
        mit_lauf!(self, l, {
            setzen(&mut l, &gruppe, an)?;
            let mut c = chat_laden(&l, &gruppe)?;
            let _ = empfangen::abholen_jetzt(&mut l, &mut c).await;
            chat_sichern(&mut l, &c)
        })
    }

    /// Ids of the muted chats and groups.
    pub async fn stumme_chats(&self) -> Ergebnis<Vec<String>> {
        if self.ist_attrappe() {
            return Ok(Vec::new());
        }
        Ok(self.offen().await?.daten.stumm.iter().cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn werte() {
        assert!(wert_gueltig(&json!({ "an": true })));
        assert!(!wert_gueltig(&json!({ "an": false })));
        assert!(!wert_gueltig(&json!({})));
        assert!(!wert_gueltig(&Value::Null));
        assert_eq!(schluessel("abc"), "stumm:abc");
    }
}
