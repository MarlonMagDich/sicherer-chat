//! Group lines (AE-29, D-47): „Ben hat Kim hinzugefügt“, „Kim hat die Gruppe verlassen“, „Ben hat
//! Kim entfernt“. Every device makes them itself from the checked commit or Welcome, never from a
//! message. A commit carries no time, so a line takes the local time, moved between the messages
//! delivered right before and after it ([`Reihe`]).

use kern::gruppe::{Kontoangabe, Kontowechsel};
use serde::{Deserialize, Serialize};

use super::inhalt::{Chat, Zustellung};
use super::{Lauf, steuerung};
use crate::api::aus_b64;
use crate::fehler::Ergebnis;

/// „… hat die Gruppe verlassen“ is shown.
pub const ZEILE_VERLASSEN: bool = true;
/// „… hat … entfernt“ is shown.
pub const ZEILE_ENTFERNT: bool = true;

/// What a system line is about.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum Systemart {
    /// Screenshot notice (AE-20); every system line stored before AE-29.
    #[default]
    Bildschirmfoto,
    /// Someone was added, left or was removed (AE-29).
    Gruppe,
}

/// Place of the group lines in the delivery order of the mailbox.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reihe {
    /// Latest place of the messages delivered so far.
    #[serde(default)]
    pub letzte: Option<u64>,
    /// Place of the last line a message was delivered after; later deliveries stay behind it.
    #[serde(default)]
    pub grenze: u64,
    /// Highest seq read; an own deposit fetched again after a lost ack does not count twice.
    #[serde(default)]
    pub bis: u64,
    /// Lines no message was delivered after yet, and the time of the message before them.
    #[serde(default)]
    pub offen: Vec<String>,
    #[serde(default)]
    pub davor: u64,
}

/// „Kim“, „Kim und Mia“, „Kim, Mia und Tom“; this account comes first as `ich`.
fn aufzaehlung(l: &[Kontoangabe], selbst: &[u8], ich: &str) -> String {
    let mut namen: Vec<&str> = Vec::new();
    if l.iter().any(|k| k.identitaet == selbst) {
        namen.push(ich);
    }
    namen.extend(
        l.iter()
            .filter(|k| k.identitaet != selbst)
            .map(|k| k.benutzername.as_str()),
    );
    match namen.split_last() {
        Some((letzter, rest)) if !rest.is_empty() => format!("{} und {letzter}", rest.join(", ")),
        Some((einziger, _)) => (*einziger).to_owned(),
        None => String::new(),
    }
}

/// Finished lines of one commit: (kind for the id, German text).
fn texte(
    w: &Kontowechsel,
    selbst: &[u8],
    verlassen: bool,
    entfernt: bool,
) -> Vec<(&'static str, String)> {
    let wer = if w.durch.identitaet == selbst {
        "Du hast".to_owned()
    } else {
        format!("{} hat", w.durch.benutzername)
    };
    let mut aus = Vec::new();
    if !w.hinzugefuegt.is_empty() {
        let n = aufzaehlung(&w.hinzugefuegt, selbst, "dich");
        aus.push(("hinzugefuegt", format!("{wer} {n} hinzugefügt")));
    }
    if verlassen && !w.verlassen.is_empty() {
        // Whoever committed the leave had no part in it and is not named.
        let n = aufzaehlung(&w.verlassen, selbst, "Du");
        let ich = w.verlassen.iter().any(|k| k.identitaet == selbst);
        let hat = match (ich, w.verlassen.len()) {
            (true, 1) => "hast",
            (true, _) => "habt",
            (false, 1) => "hat",
            (false, _) => "haben",
        };
        aus.push(("verlassen", format!("{n} {hat} die Gruppe verlassen")));
    }
    if entfernt && !w.entfernt.is_empty() {
        let n = aufzaehlung(&w.entfernt, selbst, "dich");
        aus.push(("entfernt", format!("{wer} {n} entfernt")));
    }
    aus
}

/// Lines of a merged commit; the kern is already in the epoch after it. True if one was added.
pub fn commit_anwenden(l: &mut Lauf<'_>, c: &mut Chat, w: &Kontowechsel) -> Ergebnis<bool> {
    if w.ist_leer() {
        return Ok(false);
    }
    let selbst = l.e.kern.identitaet()?;
    let epoche = l.e.kern.epoche(&aus_b64(&c.gruppe)?)?;
    let eigen = w.durch.identitaet == selbst;
    let mut neu = false;
    for (art, text) in texte(w, &selbst, ZEILE_VERLASSEN, ZEILE_ENTFERNT) {
        neu |= anhaengen(l, c, epoche, art, eigen, text);
    }
    Ok(neu)
}

/// „Ben hat dich hinzugefügt“ after joining by a Welcome of `einladend` (its verified sender).
pub fn beitritt_anwenden(l: &mut Lauf<'_>, c: &mut Chat, einladend: &str) -> Ergebnis<bool> {
    let epoche = l.e.kern.epoche(&aus_b64(&c.gruppe)?)?;
    let text = format!("{einladend} hat dich hinzugefügt");
    Ok(anhaengen(l, c, epoche, "beitritt", false, text))
}

fn anhaengen(
    l: &Lauf<'_>,
    c: &mut Chat,
    epoche: u64,
    art: &str,
    eigen: bool,
    text: String,
) -> bool {
    // Never a valid message id (22 characters), so no member can occupy it beforehand.
    let id = format!("{}:{epoche}:{art}", c.gruppe);
    if c.nachrichten.iter().any(|n| n.id == id) {
        return false;
    }
    let zuletzt = c.nachrichten.last().map_or(0, |n| n.platz());
    let davor = c.reihe.letzte.unwrap_or(zuletzt);
    if c.reihe.offen.is_empty() {
        c.reihe.davor = davor;
    }
    let jetzt = l.jetzt();
    // Not before anything delivered so far, nor before an earlier line still waiting.
    let zeit = c
        .nachrichten
        .iter()
        .filter(|n| c.reihe.offen.contains(&n.id))
        .map(|n| n.zeit)
        .fold(jetzt.max(davor), u64::max);
    c.nachrichten.push(steuerung::systemzeile(
        l,
        Systemart::Gruppe,
        id.clone(),
        zeit,
        eigen,
        text,
    ));
    c.nachrichten.sort_by_key(|n| n.platz());
    c.reihe.offen.push(id);
    c.aktivitaet = c.aktivitaet.max(jetzt);
    true
}

/// A message with sender time `zeit` was delivered: lines waiting for their successor move
/// before it, but not before the messages that preceded them. Returns `fruehestens` for the
/// message, which keeps it behind every line delivered before it. The caller sorts afterwards.
#[must_use]
pub fn geliefert(c: &mut Chat, zeit: u64) -> u64 {
    if !c.reihe.offen.is_empty() {
        let ziel = zeit.saturating_sub(1).max(c.reihe.davor);
        let offen = std::mem::take(&mut c.reihe.offen);
        for n in c.nachrichten.iter_mut().filter(|n| offen.contains(&n.id)) {
            n.zeit = n.zeit.min(ziel);
            c.reihe.grenze = c.reihe.grenze.max(n.zeit);
        }
    }
    let platz = zeit.max(c.reihe.grenze);
    c.reihe.letzte = Some(c.reihe.letzte.map_or(platz, |l| l.max(platz)));
    c.reihe.grenze
}

/// `fruehestens` of a new own message: behind every line shown now, until it is read back.
pub fn fruehestens(c: &Chat) -> u64 {
    c.nachrichten
        .iter()
        .filter(|n| c.reihe.offen.contains(&n.id))
        .map(|n| n.zeit)
        .fold(c.reihe.grenze, u64::max)
}

/// An own deposit was read back at its place `seq`. True if a line moved.
pub fn eigene_geliefert(c: &mut Chat, seq: u64) -> bool {
    if seq <= c.reihe.bis {
        return false;
    }
    let Some(i) = c.nachrichten.iter().position(|n| n.seq == Some(seq)) else {
        return false;
    };
    let vorher = c.nachrichten[i].platz();
    let mut bewegt = !c.reihe.offen.is_empty();
    let zeit = c.nachrichten[i].zeit;
    c.nachrichten[i].fruehestens = geliefert(c, zeit);
    bewegt |= c.nachrichten[i].platz() != vorher;
    if bewegt {
        c.nachrichten.sort_by_key(|n| n.platz());
    }
    // Same place: the delivery order decides, so it goes behind everything delivered before it.
    // Own messages not read back yet come later and do not count.
    let Some(i) = c.nachrichten.iter().position(|n| n.seq == Some(seq)) else {
        return bewegt;
    };
    let platz = c.nachrichten[i].platz();
    let letzte = c.nachrichten.iter().rposition(|n| {
        let aussteht = n.zustand == Some(Zustellung::WirdGesendet) || n.seq > Some(seq);
        n.platz() == platz && !aussteht
    });
    if let Some(j) = letzte.filter(|j| *j > i) {
        c.nachrichten[i..=j].rotate_left(1);
        bewegt = true;
    }
    bewegt
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(name: &str) -> Kontoangabe {
        Kontoangabe {
            identitaet: name.as_bytes().to_vec(),
            benutzername: name.into(),
        }
    }

    fn w(durch: &str, dazu: &[&str], verlassen: &[&str], entfernt: &[&str]) -> Kontowechsel {
        let l = |x: &[&str]| x.iter().map(|n| k(n)).collect();
        Kontowechsel {
            durch: k(durch),
            hinzugefuegt: l(dazu),
            verlassen: l(verlassen),
            entfernt: l(entfernt),
        }
    }

    fn t(w: &Kontowechsel, selbst: &str) -> Vec<String> {
        texte(w, selbst.as_bytes(), true, true)
            .into_iter()
            .map(|(_, t)| t)
            .collect()
    }

    #[test]
    fn deutsche_texte() {
        for (w, selbst, soll) in [
            (
                w("ben", &["kim"], &[], &[]),
                "tom",
                "ben hat kim hinzugefügt",
            ),
            (
                w("ben", &["kim"], &[], &[]),
                "ben",
                "Du hast kim hinzugefügt",
            ),
            (
                w("ben", &["kim", "mia"], &[], &[]),
                "tom",
                "ben hat kim und mia hinzugefügt",
            ),
            (
                w("ben", &["kim", "mia", "udo"], &[], &[]),
                "ben",
                "Du hast kim, mia und udo hinzugefügt",
            ),
            (
                w("ben", &[], &["kim"], &[]),
                "ben",
                "kim hat die Gruppe verlassen",
            ),
            (
                w("ben", &[], &["kim"], &[]),
                "kim",
                "Du hast die Gruppe verlassen",
            ),
            (
                w("ben", &[], &["kim", "mia"], &[]),
                "tom",
                "kim und mia haben die Gruppe verlassen",
            ),
            (
                w("ben", &[], &["kim", "mia"], &[]),
                "mia",
                "Du und kim habt die Gruppe verlassen",
            ),
            (w("ben", &[], &[], &["kim"]), "tom", "ben hat kim entfernt"),
            (
                w("ben", &[], &[], &["kim", "mia"]),
                "mia",
                "ben hat dich und kim entfernt",
            ),
        ] {
            assert_eq!(t(&w, selbst), [soll]);
        }
    }

    #[test]
    fn schalter_einzeln() {
        let w = w("ben", &["udo"], &["kim"], &["mia"]);
        let arten = |v, e| -> Vec<&str> {
            texte(&w, b"tom", v, e)
                .into_iter()
                .map(|(a, _)| a)
                .collect()
        };
        assert_eq!(arten(true, true), ["hinzugefuegt", "verlassen", "entfernt"]);
        assert_eq!(arten(false, true), ["hinzugefuegt", "entfernt"]);
        assert_eq!(arten(true, false), ["hinzugefuegt", "verlassen"]);
        assert_eq!(arten(false, false), ["hinzugefuegt"]);
    }

    /// Records of the previous version have neither field: screenshot notice, empty order.
    #[test]
    fn alte_datensaetze() {
        let n: super::super::inhalt::Nachricht = serde_json::from_value(serde_json::json!({
            "id": "a", "eigen": false, "text": "x", "zeit": 1, "empfangen": 1, "system": true
        }))
        .unwrap();
        assert_eq!(n.systemart, Systemart::Bildschirmfoto);
        assert!(!n.ist_gruppenzeile());
        let c: Chat = serde_json::from_value(serde_json::json!({
            "gruppe": "g", "leser": "l", "nachrichten": [], "eigene_seqs": [], "aktivitaet": 0,
            "update": { "zeit": 0, "nachrichten": 0 }
        }))
        .unwrap();
        assert_eq!(c.reihe, Reihe::default());
    }
}
