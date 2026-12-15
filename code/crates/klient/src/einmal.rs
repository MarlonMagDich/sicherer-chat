//! One-time view (AE-04): a text, image or file message the recipient can open once.
//!
//! - Flag `"einmal": true` inside the encrypted content (content version 2, `inhalt.rs`); the
//!   server sees an ordinary application message of the same padding bucket.
//! - The recipient sees a placeholder; [`oeffnen`] returns the content (files are downloaded and
//!   decrypted into memory, never cached), [`schliessen`] deletes text, file reference and any
//!   cached copy and keeps only „geöffnet“. A message left open (crash, lock) is closed at the
//!   next unlock ([`offene_schliessen`]).
//! - „geöffnet“ goes to the own other devices as sync item `geoeffnet:<group>:<message>` through
//!   the Konto-Gruppe (they delete it too) and to the chat as an encrypted control message
//!   `{"v":2,"art":"geoeffnet",…}` – no server metadata. The sender (all its devices) keeps only
//!   the placeholder and lists who opened it (1:1: the contact, groups: per member).

use serde_json::json;

use crate::fehler::{Ergebnis, KlientFehler};
use crate::nachrichten::inhalt::{Chat, Inhalt, Nachricht, chat_name, datei_name, neue_id};
use crate::nachrichten::{Lauf, chat_laden, chat_sichern, senden, teilnahme};
use crate::{dateien, kontogruppe};

/// Sync item key of an opened one-time message.
pub fn schluessel(gruppe: &str, nachricht: &str) -> String {
    format!("geoeffnet:{gruppe}:{nachricht}")
}

/// Content of an opened one-time message.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EinmalInhalt {
    pub text: String,
    /// File content (attachments), name and type.
    pub datei: Option<Vec<u8>>,
    pub dateiname: Option<String>,
    pub dateityp: Option<String>,
    /// Voice message length in seconds (AE-21).
    pub dauer: Option<u32>,
}

/// Drops the readable content; only the placeholder stays.
pub fn inhalt_entfernen(n: &mut Nachricht) {
    n.text.clear();
    n.datei = None;
    if let Some(e) = n.einmal.as_mut() {
        e.offen = false;
    }
}

pub fn datei_cache_entfernen(l: &mut Lauf<'_>, gruppe: &str, nachricht: &str) -> Ergebnis<()> {
    l.e.tresor.entfernen(&datei_name(gruppe, nachricht))
}

fn schon_geoeffnet() -> KlientFehler {
    KlientFehler::eingabe("Diese Einmal-Nachricht wurde schon geöffnet.")
}

/// Opens a received one-time message (once).
pub async fn oeffnen(l: &mut Lauf<'_>, gruppe: &str, id: &str) -> Ergebnis<EinmalInhalt> {
    teilnahme::teilnahme(l.e, gruppe)?;
    let mut c = chat_laden(l, gruppe)?;
    let n = c
        .nachrichten
        .iter()
        .find(|n| n.id == id)
        .cloned()
        .ok_or_else(|| KlientFehler::eingabe("Diese Nachricht gibt es nicht mehr."))?;
    let e = n
        .einmal
        .clone()
        .ok_or_else(|| KlientFehler::eingabe("Das ist keine Einmal-Nachricht."))?;
    if n.eigen || e.geoeffnet {
        return Err(schon_geoeffnet());
    }
    let datei = match &n.datei {
        Some(info) => {
            let inhalt = dateien::herunterladen(l, &c, info).await?;
            let _ = dateien::quittieren(l, &mut c, id).await;
            Some(inhalt)
        }
        None => None,
    };
    let jetzt = l.jetzt();
    if let Some(m) = c.nachrichten.iter_mut().find(|n| n.id == id) {
        m.angesehen.get_or_insert(jetzt);
        if let Some(e) = m.einmal.as_mut() {
            e.offen = true;
        }
    }
    chat_sichern(l, &c)?;
    Ok(EinmalInhalt {
        text: n.text,
        dateiname: n.datei.as_ref().map(|d| d.name.clone()),
        dateityp: n.datei.as_ref().map(|d| d.typ.clone()),
        dauer: n.datei.as_ref().and_then(|d| d.dauer),
        datei,
    })
}

/// Marks a received one-time message opened and deletes its content here; queues the sync item
/// and the receipt. True if it changed.
fn zu_machen(l: &mut Lauf<'_>, c: &mut Chat, id: &str) -> Ergebnis<bool> {
    let Some(n) = c.nachrichten.iter_mut().find(|n| n.id == id) else {
        return Ok(false);
    };
    if n.eigen || n.einmal.as_ref().is_none_or(|e| e.geoeffnet) {
        return Ok(false);
    }
    inhalt_entfernen(n);
    if let Some(e) = n.einmal.as_mut() {
        e.geoeffnet = true;
    }
    datei_cache_entfernen(l, &c.gruppe, id)?;
    let zeit = l.jetzt();
    kontogruppe::eintrag_setzen(l, &schluessel(&c.gruppe, id), json!({ "zeit": zeit }))?;
    c.steuer_ausgang.push(
        Inhalt::Geoeffnet {
            id: neue_id()?,
            zeit,
            nachricht: id.to_owned(),
        }
        .json(),
    );
    chat_sichern(l, c)?;
    Ok(true)
}

/// Closes an opened one-time message: content gone here and on the own other devices, the
/// sender gets „geöffnet“.
pub async fn schliessen(l: &mut Lauf<'_>, gruppe: &str, id: &str) -> Ergebnis<()> {
    let mut c = chat_laden(l, gruppe)?;
    if zu_machen(l, &mut c, id)? {
        let _ = senden::ausgang_jetzt(l, &mut c).await;
        chat_sichern(l, &c)?;
    }
    Ok(())
}

/// After unlock: closes one-time messages left open (crash, lock while shown).
pub fn offene_schliessen(l: &mut Lauf<'_>) -> Ergebnis<()> {
    for g in teilnahme::alle_chats(l.e)? {
        let Some(mut c) = l.e.tresor.lesen_json::<Chat>(&chat_name(&g))? else {
            continue;
        };
        let offen: Vec<String> = c
            .nachrichten
            .iter()
            .filter(|n| n.einmal.as_ref().is_some_and(|e| e.offen))
            .map(|n| n.id.clone())
            .collect();
        for id in offen {
            zu_machen(l, &mut c, &id)?;
        }
    }
    Ok(())
}

/// Sync item from another own device: the message was opened there.
pub fn geoeffnet_anwenden(l: &mut Lauf<'_>, gruppe: &str, id: &str) -> Ergebnis<()> {
    let Some(mut c) = l.e.tresor.lesen_json::<Chat>(&chat_name(gruppe))? else {
        return Ok(());
    };
    let Some(n) = c.nachrichten.iter_mut().find(|n| n.id == id) else {
        return Ok(());
    };
    if n.eigen || n.einmal.as_ref().is_none_or(|e| e.geoeffnet) {
        return Ok(());
    }
    inhalt_entfernen(n);
    if let Some(e) = n.einmal.as_mut() {
        e.geoeffnet = true;
    }
    datei_cache_entfernen(l, gruppe, id)?;
    chat_sichern(l, &c)
}

/// Receipt `geoeffnet` in a chat. From an own device: the message was opened there (delete
/// here too). From another member: record who opened an own message. True if the chat changed.
pub fn quittung_anwenden(
    l: &mut Lauf<'_>,
    c: &mut Chat,
    nachricht: &str,
    eigen: bool,
    wer: &str,
) -> Ergebnis<bool> {
    let Some(n) = c.nachrichten.iter_mut().find(|n| n.id == nachricht) else {
        return Ok(false);
    };
    let Some(e) = n.einmal.as_mut() else {
        return Ok(false);
    };
    if n.eigen {
        if eigen || wer.is_empty() || e.geoeffnet_von.iter().any(|x| x == wer) {
            return Ok(false);
        }
        e.geoeffnet = true;
        e.geoeffnet_von.push(wer.to_owned());
        return Ok(true);
    }
    if !eigen || e.geoeffnet {
        return Ok(false);
    }
    e.geoeffnet = true;
    inhalt_entfernen(n);
    datei_cache_entfernen(l, &c.gruppe, nachricht)?;
    Ok(true)
}
