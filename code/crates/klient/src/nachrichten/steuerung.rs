//! Encrypted control messages of a chat (AE-20, BA-29). They travel as ordinary MLS application
//! messages of the same padding bucket (`inhalt.rs`, content version 2), so the server learns
//! nothing new; older cores drop the unknown `art`.
//!
//! - `loeschen`: the sender deletes its own message for everyone – locally at once, then on the
//!   recipients' and on its own other devices (all are members of the chat group).
//! - `bildschirmfoto`: the sender took a screenshot of `beschreibung`; every member (and the
//!   sender's other devices) gets a system line in that chat.
//! - `schutzstatus`: the sender device's screenshot protection is on/off; members keep a list of
//!   devices without protection for the chat warning. Queued on change and in every new chat
//!   (sync compares the stored own state with what each chat got last).

use crate::fehler::{Ergebnis, KlientFehler};
use crate::nachrichten::empfangen::Absender;
use crate::nachrichten::inhalt::{Chat, Inhalt, MAX_BESCHREIBUNG, Nachricht, datei_name, neue_id};
use crate::nachrichten::teilnahme::{Partner, Teilnahme};
use crate::nachrichten::{Lauf, chat_laden, chat_sichern, senden, teilnahme};

/// Store record of the own screenshot protection state (set by the app).
const SCHUTZ: &str = "schutzstatus";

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

/// Name shown for the sender of a control message: group member or the 1:1 contact.
pub fn anzeigename(t: &Teilnahme, absender: Option<&Absender>) -> String {
    match (&t.partner, absender) {
        (_, Some(a)) => a.name.clone(),
        (Partner::Kontakt(k), None) => k.name.clone(),
        _ => String::new(),
    }
}

fn systemzeile(l: &Lauf<'_>, id: String, zeit: u64, eigen: bool, text: String) -> Nachricht {
    let jetzt = l.jetzt();
    Nachricht {
        id,
        eigen,
        text,
        zeit,
        empfangen: jetzt,
        angesehen: eigen.then_some(jetzt),
        zustand: None,
        seq: None,
        absender: None,
        absender_identitaet: None,
        datei: None,
        quittiert: false,
        einmal: None,
        unbekannt: false,
        system: true,
    }
}

fn foto_text(eigen: bool, wer: &str, beschreibung: &str) -> String {
    if eigen {
        format!("Du hast einen Screenshot gemacht: {beschreibung}")
    } else if wer.is_empty() {
        format!("Ein Mitglied hat einen Screenshot gemacht: {beschreibung}")
    } else {
        format!("{wer} hat einen Screenshot gemacht: {beschreibung}")
    }
}

/// Screenshot notice (AE-20): a system line here and the encrypted `bildschirmfoto` to every
/// given chat. Chats that are gone or ended are skipped.
pub async fn bildschirmfoto_melden(
    l: &mut Lauf<'_>,
    gruppen: &[String],
    beschreibung: &str,
) -> Ergebnis<()> {
    let beschreibung: String = beschreibung
        .chars()
        .filter(|z| !z.is_control())
        .take(MAX_BESCHREIBUNG)
        .collect();
    let beschreibung = beschreibung.trim();
    if beschreibung.is_empty() {
        return Err(KlientFehler::eingabe("Beschreibung fehlt."));
    }
    for g in gruppen {
        let Ok(t) = teilnahme::teilnahme(l.e, g) else {
            continue;
        };
        if t.ist_konto() {
            continue;
        }
        let mut c = chat_laden(l, g)?;
        if c.beendet {
            continue;
        }
        let id = neue_id()?;
        let zeit = l.jetzt();
        let n = systemzeile(l, id.clone(), zeit, true, foto_text(true, "", beschreibung));
        c.nachrichten.push(n);
        c.aktivitaet = c.aktivitaet.max(zeit);
        c.steuer_ausgang.push(
            Inhalt::Bildschirmfoto {
                id,
                zeit,
                beschreibung: beschreibung.to_owned(),
            }
            .json(),
        );
        chat_sichern(l, &c)?;
        let _ = senden::ausgang_jetzt(l, &mut c).await;
        chat_sichern(l, &c)?;
    }
    Ok(())
}

/// Received `bildschirmfoto`: system line in this chat (own other device: „Du hast …“).
pub fn bildschirmfoto_anwenden(
    l: &mut Lauf<'_>,
    c: &mut Chat,
    id: String,
    zeit: u64,
    beschreibung: &str,
    eigen: bool,
    wer: &str,
) -> Ergebnis<bool> {
    if c.nachrichten.iter().any(|n| n.id == id) {
        return Ok(false);
    }
    let n = systemzeile(l, id, zeit, eigen, foto_text(eigen, wer, beschreibung));
    c.nachrichten.push(n);
    c.nachrichten.sort_by_key(|n| n.zeit);
    c.aktivitaet = c.aktivitaet.max(l.jetzt());
    Ok(true)
}

/// Received `schutzstatus` of another member's device. True if the chat warning changed.
pub fn schutzstatus_anwenden(
    c: &mut Chat,
    geraet: &str,
    wer: &str,
    bildschirmschutz: bool,
    eigen: bool,
) -> bool {
    if eigen {
        return false;
    }
    if bildschirmschutz {
        c.ohne_schutz.remove(geraet).is_some()
    } else {
        c.ohne_schutz
            .insert(geraet.to_owned(), wer.to_owned())
            .as_deref()
            != Some(wer)
    }
}

/// Queues the own protection state in `c` if it changed since the last one sent there.
pub fn schutz_einreihen(l: &Lauf<'_>, c: &mut Chat) -> Ergebnis<bool> {
    let Some(an) = l.e.tresor.lesen_json::<bool>(SCHUTZ)? else {
        return Ok(false);
    };
    if c.schutz_gesendet == Some(an) || c.beendet {
        return Ok(false);
    }
    if teilnahme::teilnahme(l.e, &c.gruppe)?.ist_konto() {
        return Ok(false);
    }
    c.steuer_ausgang.push(
        Inhalt::Schutzstatus {
            id: neue_id()?,
            zeit: l.jetzt(),
            bildschirmschutz: an,
        }
        .json(),
    );
    c.schutz_gesendet = Some(an);
    Ok(true)
}

/// The app reports its screenshot protection (on change and at start); every chat gets it.
pub async fn schutzstatus_setzen(l: &mut Lauf<'_>, bildschirmschutz: bool) -> Ergebnis<()> {
    l.e.tresor.schreiben_json(SCHUTZ, &bildschirmschutz)?;
    for g in teilnahme::alle_chats(l.e)? {
        let mut c = chat_laden(l, &g)?;
        if schutz_einreihen(l, &mut c)? {
            chat_sichern(l, &c)?;
            let _ = senden::ausgang_jetzt(l, &mut c).await;
            chat_sichern(l, &c)?;
        }
    }
    Ok(())
}

/// Names of other members' devices without screenshot protection (deduplicated, sorted).
pub fn ohne_schutz_namen(c: &Chat) -> Vec<String> {
    let mut v: Vec<String> = c.ohne_schutz.values().cloned().collect();
    v.sort();
    v.dedup();
    v
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn steuerinhalte_lesen() {
        let id = "AAAAAAAAAAAAAAAAAAAAAA";
        for i in [
            Inhalt::Loeschen {
                id: id.into(),
                zeit: 1,
                nachricht: id.into(),
            },
            Inhalt::Bildschirmfoto {
                id: id.into(),
                zeit: 1,
                beschreibung: "Chat mit bert".into(),
            },
            Inhalt::Schutzstatus {
                id: id.into(),
                zeit: 1,
                bildschirmschutz: false,
            },
        ] {
            assert_eq!(Inhalt::lesen(&i.kodieren()), Some(i));
        }
        for falsch in [
            json!({"v": 1, "art": "loeschen", "id": id, "zeit": 1, "nachricht": id}),
            json!({"v": 2, "art": "loeschen", "id": id, "zeit": 1, "nachricht": "x"}),
            json!({"v": 2, "art": "bildschirmfoto", "id": id, "zeit": 1, "beschreibung": "a\nb"}),
            json!({"v": 2, "art": "bildschirmfoto", "id": id, "zeit": 1, "beschreibung": "x".repeat(201)}),
            json!({"v": 2, "art": "schutzstatus", "id": id, "zeit": 1, "bildschirmschutz": "nein"}),
        ] {
            assert_eq!(Inhalt::aus_json(&falsch), None, "{falsch}");
        }
    }

    #[test]
    fn schutzstatus_pro_geraet() {
        let mut c: Chat = serde_json::from_value(json!({
            "gruppe": "g", "leser": "l", "nachrichten": [], "eigene_seqs": [], "aktivitaet": 0,
            "update": {"zeit": 0, "nachrichten": 0}
        }))
        .unwrap();
        assert!(!schutzstatus_anwenden(&mut c, "g1", "anna", false, true));
        assert!(schutzstatus_anwenden(&mut c, "g1", "anna", false, false));
        assert!(!schutzstatus_anwenden(&mut c, "g1", "anna", false, false));
        assert!(schutzstatus_anwenden(&mut c, "g2", "anna", false, false));
        assert_eq!(ohne_schutz_namen(&c), vec!["anna"]);
        assert!(schutzstatus_anwenden(&mut c, "g1", "anna", true, false));
        assert_eq!(ohne_schutz_namen(&c), vec!["anna"]);
        assert!(schutzstatus_anwenden(&mut c, "g2", "anna", true, false));
        assert!(ohne_schutz_namen(&c).is_empty());
    }
}
