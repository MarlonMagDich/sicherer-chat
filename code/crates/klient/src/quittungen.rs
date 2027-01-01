//! Read receipts and typing switch „Lesebestätigungen“ (R-35, D-40, AE-23). One switch global
//! (default on) plus an optional per-chat override; it covers the typing indicator too. Both
//! live in the account data (`Kontodaten::quittungen_aus`, `quittungen_chats`, encrypted) and
//! travel to the own devices as sync items `quittungen` → `{an}` (global) and
//! `quittungen:<chat id>` → `{an}` (per chat; `null` = follow the global switch). Old clients
//! drop the unknown items.
//!
//! Coupling: every `gelesen`/`tippt` carries the sender's own effective flag; a side that is off
//! sends neither, ignores incoming ones and drops the stored read state, so with one side off
//! both sides see nothing. When a chat turns off on this device it sends one last `gelesen`
//! with `an: false` (no position), so the other side drops what it knows too. Groups: the same
//! per member (each member's flag travels with its own signals).

use serde_json::{Value, json};

use crate::Klient;
use crate::fehler::{Ergebnis, KlientFehler};
use crate::nachrichten::inhalt::{Chat, Inhalt, MAX_GELESEN_BIS, neue_id};
use crate::nachrichten::{Lauf, chat_laden, chat_sichern, mit_lauf, teilnahme};
use crate::sperre::Entsperrt;
use crate::{konto, kontogruppe};

/// Sync item key of the global switch and prefix of the per-chat items.
pub const ART: &str = "quittungen";

pub fn schluessel(chat: Option<&str>) -> String {
    match chat {
        Some(c) => format!("{ART}:{c}"),
        None => ART.to_owned(),
    }
}

/// Valid item value (`null` is valid for every key: per chat = follow the global switch).
pub fn wert_gueltig(w: &Value) -> bool {
    w.get("an").and_then(Value::as_bool).is_some()
}

/// The global switch.
pub fn global_an(e: &Entsperrt) -> bool {
    !e.daten.quittungen_aus
}

/// This device's effective switch for a chat (per-chat override, else the global one).
pub fn eigen_an(e: &Entsperrt, chat: &str) -> bool {
    e.daten
        .quittungen_chats
        .get(chat)
        .copied()
        .unwrap_or_else(|| global_an(e))
}

/// Whether this side may send `gelesen` positions or `tippt` into `c`. 1:1: own switch on and
/// the contact's setting known and on. Groups, per member (AU-39, D-40): own switch on and at
/// least one other current member not reported off; a member who is off drops incoming
/// signals and sends none, the members who are on still see each other.
pub fn senden_erlaubt(e: &Entsperrt, c: &Chat) -> Ergebnis<bool> {
    if !eigen_an(e, &c.gruppe) {
        return Ok(false);
    }
    let t = teilnahme::teilnahme(e, &c.gruppe)?;
    if let teilnahme::Partner::Gruppe(g) = &t.partner {
        return Ok(g
            .mitglieder
            .iter()
            .any(|m| !m.eigen && !c.quittungen_aus_von.contains(&m.identitaet)));
    }
    if c.quittungen_aus_von.is_empty() && c.quittungen_bekannt.is_none() {
        return Ok(true);
    }
    // A peer whose setting has not arrived yet counts as off (BA-33 R3): its notice may still
    // be on the way after contact or group set-up.
    if let Some(bekannt) = &c.quittungen_bekannt {
        let unbekannt = match &t.partner {
            teilnahme::Partner::Kontakt(k) => !bekannt.contains(&k.identitaet),
            _ => true,
        };
        if unbekannt {
            return Ok(false);
        }
    }
    Ok(c.quittungen_aus_von.is_empty())
}

/// The message ids a `gelesen` acknowledges (BA-33 R3): other members' messages this device
/// has viewed and not reported yet. Explicit ids instead of a range, so neither delivery order
/// (paired devices, late messages) nor clocks matter. Messages stored before BA-33
/// count like any other: acknowledged if viewed, never otherwise (repair 7).
pub fn ungemeldet(c: &Chat) -> Vec<String> {
    c.nachrichten
        .iter()
        .filter(|n| !n.eigen && !n.system && !n.gemeldet && n.angesehen.is_some())
        .map(|n| n.id.clone())
        .collect()
}

/// Forgets which receipts were reported, so every viewed message is acknowledged again (after
/// either side was off: the queued ones may have been dropped).
pub fn neu_melden(c: &mut Chat) {
    for n in &mut c.nachrichten {
        n.gemeldet = false;
    }
}

/// Queues `gelesen` packets for the viewed, unreported messages (at most
/// [`MAX_GELESEN_BIS`] ids each), if allowed. True if one was queued.
pub fn gelesen_einreihen(l: &mut Lauf<'_>, c: &mut Chat) -> Ergebnis<bool> {
    if !senden_erlaubt(l.e, c)? {
        return Ok(false);
    }
    let ids = ungemeldet(c);
    if ids.is_empty() {
        return Ok(false);
    }
    for teil in ids.chunks(MAX_GELESEN_BIS) {
        c.steuer_ausgang.push(
            Inhalt::Gelesen {
                id: neue_id()?,
                zeit: l.jetzt(),
                bis: teil.to_vec(),
                an: true,
            }
            .json(),
        );
    }
    for n in &mut c.nachrichten {
        if ids.contains(&n.id) {
            n.gemeldet = true;
        }
    }
    Ok(true)
}

/// Announces that this side is on again (`gelesen` with `an: true`), independent of read
/// positions and of what the other side last reported, so a contact that remembers this side
/// as off clears that flag; then acknowledges the viewed messages while that is allowed.
fn an_ansagen(l: &mut Lauf<'_>, c: &mut Chat) -> Ergebnis<()> {
    neu_melden(c);
    c.steuer_ausgang.push(
        Inhalt::Gelesen {
            id: neue_id()?,
            zeit: l.jetzt(),
            bis: Vec::new(),
            an: true,
        }
        .json(),
    );
    gelesen_einreihen(l, c)?;
    Ok(())
}

/// Stores every chat that exists only as a membership so far: `chat_laden` queues the
/// announcement of this side's setting into a fresh chat, so a new contact (or group) learns
/// it right away (BA-33 R2/R3). Returns those chats.
pub(crate) fn neue_chats_ansagen(l: &mut Lauf<'_>) -> Ergebnis<Vec<String>> {
    let mut neu = Vec::new();
    for g in teilnahme::alle_chats(l.e)? {
        if teilnahme::finden(l.e, &g)?.is_none_or(|t| t.ist_konto())
            || l.e
                .tresor
                .lesen_json::<Chat>(&crate::nachrichten::inhalt::chat_name(&g))?
                .is_some()
        {
            continue;
        }
        let c = chat_laden(l, &g)?;
        chat_sichern(l, &c)?;
        neu.push(g);
    }
    Ok(neu)
}

impl Klient {
    /// After a contact or group was set up: announce „off“ into its new chat right away.
    pub(crate) async fn quittungen_neue_chats(&self) {
        let neu: Ergebnis<Vec<String>> =
            async { mit_lauf!(self, l, neue_chats_ansagen(&mut l)) }.await;
        for g in neu.unwrap_or_default() {
            self.ausgang_anstossen(g.clone());
            self.neuen_chat_abonnieren(g);
        }
    }

    /// Subscribes the chats joined from the inbox, i.e. those not in `vorher`.
    pub(crate) async fn beigetretene_abonnieren(&self, vorher: &[String]) -> Ergebnis<()> {
        for g in mit_lauf!(self, l, teilnahme::alle_chats(l.e))? {
            if !vorher.contains(&g) {
                self.neuen_chat_abonnieren(g);
            }
        }
        Ok(())
    }

    /// The server pushes only mailboxes fetched on this connection: fetches the new chat once, so
    /// that the answer to a request arrives while the app is open (BA-41). The chat stays in
    /// `abos` until that fetch worked.
    fn neuen_chat_abonnieren(&self, gruppe: String) {
        self.abos().entry(gruppe.clone()).or_insert(false);
        self.abo_starten(gruppe);
    }

    /// Takes up the fetches still open (back in the foreground, unlocked again).
    pub(crate) fn offene_abonnieren(&self) {
        let offen: Vec<String> = self.abos().keys().cloned().collect();
        for g in offen {
            self.abo_starten(g);
        }
    }

    fn abos(&self) -> std::sync::MutexGuard<'_, std::collections::HashMap<String, bool>> {
        self.abos.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// One task per chat; in the background or locked it ends and the chat stays noted.
    fn abo_starten(&self, gruppe: String) {
        let Some(k) = self.selbst.upgrade().filter(|k| k.im_vordergrund()) else {
            return;
        };
        match self.abos().get_mut(&gruppe) {
            Some(laeuft) if !*laeuft => *laeuft = true,
            _ => return,
        }
        let schwach = self.selbst.clone();
        drop(k);
        tokio::spawn(async move {
            let mut versuch = 0;
            loop {
                let Some(k) = schwach.upgrade() else { return };
                if !k.im_vordergrund() || !k.ist_offen().await {
                    if let Some(laeuft) = k.abos().get_mut(&gruppe) {
                        *laeuft = false;
                    }
                    // Foreground and unlocked again just now: that call still saw this task.
                    if k.im_vordergrund() && k.ist_offen().await {
                        k.abo_starten(gruppe);
                    }
                    return;
                }
                let geholt = k.ohne_sperre_abholen(&gruppe).await.is_ok();
                k.relais_im_hintergrund_schliessen().await;
                if geholt || !k.chat_vorhanden(&gruppe).await {
                    k.abos().remove(&gruppe);
                    return;
                }
                drop(k);
                tokio::time::sleep(crate::relais::wartezeit(versuch, 0.5)).await;
                versuch += 1;
            }
        });
    }

    /// Whether the chat still exists; `true` if that cannot be read now (locked).
    async fn chat_vorhanden(&self, gruppe: &str) -> bool {
        let alle: Ergebnis<Vec<String>> =
            async { mit_lauf!(self, l, teilnahme::alle_chats(l.e)) }.await;
        alle.map_or(true, |a| a.iter().any(|g| g == gruppe))
    }
}

/// Drops queued `gelesen` that carry read positions (the announcement and `an: false` stay).
pub fn positionen_verwerfen(c: &mut Chat) {
    c.steuer_ausgang.retain(|i| !traegt_position(i));
}

/// Whether a queued control item is a `gelesen` with read positions.
pub fn traegt_position(i: &Value) -> bool {
    i.get("art").and_then(Value::as_str) == Some("gelesen")
        && i.get("bis").is_some_and(|b| !b.is_null())
}

/// The effective switch of a chat changed on this device (`von` → `zu`). Off: drop the stored
/// read state, forget pending signals and (only on the device that made the change, `melden`)
/// queue one `gelesen` with `an: false`. On: announce it (`an: true`, viewed positions only).
fn umgeschaltet(l: &mut Lauf<'_>, chat: &str, von: bool, zu: bool, melden: bool) -> Ergebnis<()> {
    if von == zu {
        return Ok(());
    }
    let mut c = chat_laden(l, chat)?;
    if zu {
        neu_melden(&mut c);
        if melden {
            an_ansagen(l, &mut c)?;
        }
    } else {
        c.gelesen_durch.clear();
        neu_melden(&mut c);
        c.steuer_ausgang
            .retain(|i| i.get("art").and_then(Value::as_str) != Some("gelesen"));
        if melden {
            c.steuer_ausgang.push(
                Inhalt::Gelesen {
                    id: neue_id()?,
                    zeit: l.jetzt(),
                    bis: Vec::new(),
                    an: false,
                }
                .json(),
            );
        }
    }
    l.tippen.push((chat.to_owned(), None));
    l.geaendert.insert(chat.to_owned());
    chat_sichern(l, &c)
}

/// Effective switch of every chat (to compare before/after a global change).
fn alle_effektiv(e: &Entsperrt) -> Ergebnis<Vec<(String, bool)>> {
    Ok(teilnahme::alle_chats(e)?
        .into_iter()
        .filter(|g| {
            teilnahme::finden(e, g)
                .ok()
                .flatten()
                .is_some_and(|t| !t.ist_konto())
        })
        .map(|g| {
            let an = eigen_an(e, &g);
            (g, an)
        })
        .collect())
}

fn global_uebernehmen(l: &mut Lauf<'_>, an: bool, melden: bool) -> Ergebnis<bool> {
    if global_an(l.e) == an {
        return Ok(false);
    }
    let vorher = alle_effektiv(l.e)?;
    l.e.daten.quittungen_aus = !an;
    konto::speichern(l.e)?;
    for (g, war) in vorher {
        let ist = eigen_an(l.e, &g);
        umgeschaltet(l, &g, war, ist, melden)?;
    }
    Ok(true)
}

fn chat_uebernehmen(
    l: &mut Lauf<'_>,
    chat: &str,
    an: Option<bool>,
    melden: bool,
) -> Ergebnis<bool> {
    if l.e.daten.quittungen_chats.get(chat).copied() == an {
        return Ok(false);
    }
    let war = eigen_an(l.e, chat);
    match an {
        Some(a) => l.e.daten.quittungen_chats.insert(chat.to_owned(), a),
        None => l.e.daten.quittungen_chats.remove(chat),
    };
    konto::speichern(l.e)?;
    let ist = eigen_an(l.e, chat);
    umgeschaltet(l, chat, war, ist, melden)?;
    Ok(true)
}

/// Sets the global switch here and queues the item for the own devices.
pub fn global_setzen(l: &mut Lauf<'_>, an: bool) -> Ergebnis<()> {
    if global_uebernehmen(l, an, true)? {
        kontogruppe::eintrag_setzen(l, &schluessel(None), json!({ "an": an }))?;
    }
    Ok(())
}

/// Sets (`Some`) or clears (`None`, follow the global switch) the override of a chat.
pub fn chat_setzen(l: &mut Lauf<'_>, chat: &str, an: Option<bool>) -> Ergebnis<()> {
    let t = teilnahme::finden(l.e, chat)?;
    if t.as_ref().is_none_or(|t| t.ist_konto()) {
        return Err(KlientFehler::eingabe("Diesen Chat gibt es nicht mehr."));
    }
    if chat_uebernehmen(l, chat, an, true)? {
        let wert = an.map_or(Value::Null, |a| json!({ "an": a }));
        kontogruppe::eintrag_setzen(l, &schluessel(Some(chat)), wert)?;
    }
    Ok(())
}

/// Applies a winning sync item from another own device (`chat` = `None` for the global item).
pub fn anwenden(l: &mut Lauf<'_>, chat: Option<&str>, w: &Value) -> Ergebnis<()> {
    let an = w.get("an").and_then(Value::as_bool);
    match chat {
        None => {
            global_uebernehmen(l, an.unwrap_or(true), false)?;
        }
        Some(c) => {
            if teilnahme::finden(l.e, c)?.is_some() {
                chat_uebernehmen(l, c, an, false)?;
            } else {
                // Chat not here (yet): keep the override for when it arrives.
                match an {
                    Some(a) => l.e.daten.quittungen_chats.insert(c.to_owned(), a),
                    None => l.e.daten.quittungen_chats.remove(c),
                };
                konto::speichern(l.e)?;
            }
        }
    }
    Ok(())
}

/// Read-receipt setting of one chat for the UI.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Quittungseinstellung {
    /// Own effective switch in this chat.
    pub an: bool,
    /// Per-chat override (`None` = follows the global switch).
    pub eigene_wahl: Option<bool>,
    /// 1:1: the contact has turned read receipts off, so neither side sees any.
    pub partner_aus: bool,
}

#[uniffi::export(async_runtime = "tokio")]
impl Klient {
    /// Global switch „Lesebestätigungen“ (also covers the typing indicator; default on).
    pub async fn quittungen(&self) -> Ergebnis<bool> {
        if self.ist_attrappe() {
            return Ok(true);
        }
        Ok(global_an(&*self.offen().await?))
    }

    /// Sets the global switch on all own devices.
    pub async fn quittungen_setzen(&self, an: bool) -> Ergebnis<()> {
        mit_lauf!(self, l, {
            global_setzen(&mut l, an)?;
            Ok::<_, KlientFehler>(())
        })?;
        self.ausgang_anstossen_alle();
        Ok(())
    }

    /// Read-receipt setting of a chat.
    pub async fn chat_quittungen(&self, gruppe: String) -> Ergebnis<Quittungseinstellung> {
        mit_lauf!(self, l, {
            teilnahme::teilnahme(l.e, &gruppe)?;
            let c = chat_laden(&l, &gruppe)?;
            Ok(Quittungseinstellung {
                an: eigen_an(l.e, &gruppe),
                eigene_wahl: l.e.daten.quittungen_chats.get(&gruppe).copied(),
                partner_aus: teilnahme::teilnahme(l.e, &gruppe)?.ist_kontakt()
                    && !c.quittungen_aus_von.is_empty(),
            })
        })
    }

    /// Sets the per-chat override (`None` = follow the global switch) on all own devices.
    pub async fn chat_quittungen_setzen(&self, gruppe: String, an: Option<bool>) -> Ergebnis<()> {
        mit_lauf!(self, l, chat_setzen(&mut l, &gruppe, an))?;
        self.ausgang_anstossen(gruppe);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn werte() {
        assert!(wert_gueltig(&json!({ "an": true })));
        assert!(wert_gueltig(&json!({ "an": false })));
        assert!(!wert_gueltig(&json!({})));
        assert!(!wert_gueltig(&Value::Null));
        assert_eq!(schluessel(None), "quittungen");
        assert_eq!(schluessel(Some("abc")), "quittungen:abc");
    }

    /// A receipt names explicit ids, so an upgraded chat with read and unread history reports
    /// exactly the viewed messages, stored before BA-33 (no `gemeldet`) or after.
    #[test]
    fn altbestand_meldet_nur_angesehene() {
        let n = |id: &str, eigen: bool, gemeldet: Option<bool>, angesehen: Option<u64>| {
            let mut v = json!({"id": id, "eigen": eigen, "text": "", "zeit": 1, "empfangen": 1,
                "angesehen": angesehen});
            if let Some(g) = gemeldet {
                v["gemeldet"] = json!(g);
            }
            v
        };
        let mut c: Chat = serde_json::from_value(json!({
            "gruppe": "g", "leser": "l", "eigene_seqs": [], "aktivitaet": 0,
            "update": {"zeit": 0, "nachrichten": 0},
            "nachrichten": [
                n("alt-gelesen", false, None, Some(5)),
                n("alt-ungelesen", false, None, None),
                n("neu-gelesen", false, Some(false), Some(6)),
                n("neu-ungelesen", false, Some(false), None),
            ],
        }))
        .unwrap();
        assert_eq!(ungemeldet(&c), ["alt-gelesen", "neu-gelesen"]);
        for i in [0, 2] {
            c.nachrichten[i].gemeldet = true;
        }
        assert!(ungemeldet(&c).is_empty());
        neu_melden(&mut c);
        assert_eq!(ungemeldet(&c), ["alt-gelesen", "neu-gelesen"]);
    }
}
