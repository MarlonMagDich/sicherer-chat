//! Encrypted control messages of a chat (AE-20, BA-29). They travel as ordinary MLS application
//! messages of the same padding bucket (`inhalt.rs`, content version 2), so the server learns
//! nothing new; older cores drop the unknown `art`.
//!
//! - `loeschen`: the sender deletes its own message for everyone – locally at once, then on the
//!   recipients' and on its own other devices (all are members of the chat group).

use crate::fehler::{Ergebnis, KlientFehler};
use crate::nachrichten::empfangen::Absender;
use crate::nachrichten::inhalt::{Chat, Inhalt, datei_name, neue_id};
use crate::nachrichten::{Lauf, chat_laden, chat_sichern, senden, teilnahme};

/// Removes message `id` and its cached file from the chat. True if it was there.
fn entfernen(l: &mut Lauf<'_>, c: &mut Chat, id: &str) -> Ergebnis<bool> {
    let vorher = c.nachrichten.len();
    c.nachrichten.retain(|n| n.id != id);
    if c.nachrichten.len() == vorher {
        return Ok(false);
    }
    l.e.tresor.entfernen(&datei_name(&c.gruppe, id))?;
    Ok(true)
}

/// Deletes an own message for everyone: gone here at once, the encrypted `loeschen` is queued
/// and sent now if possible (otherwise with the offline queue).
pub async fn fuer_alle_loeschen(l: &mut Lauf<'_>, gruppe: &str, id: &str) -> Ergebnis<()> {
    teilnahme::teilnahme(l.e, gruppe)?;
    let mut c = chat_laden(l, gruppe)?;
    let n = c
        .nachrichten
        .iter()
        .find(|n| n.id == id)
        .ok_or_else(|| KlientFehler::eingabe("Diese Nachricht gibt es nicht mehr."))?;
    if !n.eigen {
        return Err(KlientFehler::eingabe(
            "Nur eigene Nachrichten können für alle gelöscht werden.",
        ));
    }
    entfernen(l, &mut c, id)?;
    c.steuer_ausgang.push(
        Inhalt::Loeschen {
            id: neue_id()?,
            zeit: l.jetzt(),
            nachricht: id.to_owned(),
        }
        .json(),
    );
    chat_sichern(l, &c)?;
    let _ = senden::ausgang_jetzt(l, &mut c).await;
    chat_sichern(l, &c)
}

/// Received `loeschen`: only the original sender may delete (own device → own message; contact
/// or group member → a message of that same sender). True if the chat changed.
pub fn loeschen_anwenden(
    l: &mut Lauf<'_>,
    c: &mut Chat,
    nachricht: &str,
    eigen: bool,
    absender: Option<&Absender>,
) -> Ergebnis<bool> {
    let Some(n) = c.nachrichten.iter().find(|n| n.id == nachricht) else {
        return Ok(false);
    };
    let darf = if eigen {
        n.eigen
    } else {
        !n.eigen
            && match absender {
                // Group: the same member (account identity from the co-signed credential).
                Some(a) => n.absender_identitaet.as_deref() == Some(a.identitaet.as_str()),
                // 1:1: every non-own message is the contact's.
                None => n.absender_identitaet.is_none(),
            }
    };
    if !darf {
        return Ok(false);
    }
    entfernen(l, c, nachricht)
}
