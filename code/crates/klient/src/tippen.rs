//! Typing indicator (R-35, D-40, AE-23): memory only, never stored. Incoming `tippt` signals
//! (ephemeral relay, `nachrichten::steuerung`) mark a member as typing for [`ABLAUF_MS`]; a stop
//! signal, a message from that member or the switch turning off ends it earlier. Outgoing
//! signals are throttled to one per [`ABSTAND_MS`] per chat (the server allows ~1 per 3 s and
//! drops the rest); a change inside that gap goes out when it ends. While typing, a timer
//! repeats the start every [`AUFFRISCHEN_MS`] so the other side's expiry does not hide it;
//! without any input for [`LEERLAUF_MS`] typing counts as stopped.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use crate::Klient;
use crate::fehler::{Ergebnis, KlientFehler};
use crate::nachrichten::{mit_lauf, steuerung};

/// A typing state expires after 6 s without a new start.
pub const ABLAUF_MS: u64 = 6_000;
/// Minimum gap between two own signals in one chat: the server's 3 s plus network jitter.
pub const ABSTAND_MS: u64 = 3_200;
/// Repeat the start while typing.
pub const AUFFRISCHEN_MS: u64 = 4_000;
/// Without a further input change the user no longer counts as typing.
pub const LEERLAUF_MS: u64 = 10_000;

/// One received typing signal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tippsignal {
    /// Account identity of the sender (base64url).
    pub wer: String,
    /// Display name (contact name or group member name).
    pub name: String,
    pub tippt: bool,
}

/// Own typing in one chat.
#[derive(Default)]
struct Eigen {
    /// What the user does, and when the input last changed.
    tippt: bool,
    eingabe: u64,
    /// (time, state) of the last signal sent.
    gesendet: Option<(u64, bool)>,
    /// A timer task looks after this chat.
    takt: bool,
}

impl Eigen {
    /// When the next signal is due (`None` = the other side is up to date).
    fn faellig_ab(&self) -> Option<u64> {
        match self.gesendet {
            None => self.tippt.then_some(0),
            Some((zeit, zustand)) if zustand != self.tippt => Some(zeit + ABSTAND_MS),
            Some((zeit, _)) => self.tippt.then_some(zeit + AUFFRISCHEN_MS),
        }
    }
}

#[derive(Default)]
pub struct Tippzustand {
    /// Chat → sender identity → (name, typing until ms).
    empfangen: HashMap<String, HashMap<String, (String, u64)>>,
    /// Chat → own typing.
    eigene: HashMap<String, Eigen>,
}

impl Tippzustand {
    /// Applies a signal (`None` = clear the chat). True if the visible state changed.
    pub fn anwenden(&mut self, chat: &str, s: Option<Tippsignal>, jetzt: u64) -> bool {
        let vorher = self.namen(chat, jetzt);
        match s {
            None => {
                self.empfangen.remove(chat);
                self.eigene.remove(chat);
            }
            Some(s) if s.tippt => {
                self.empfangen
                    .entry(chat.to_owned())
                    .or_default()
                    .insert(s.wer, (s.name, jetzt + ABLAUF_MS));
            }
            Some(s) => {
                if let Some(m) = self.empfangen.get_mut(chat) {
                    m.remove(&s.wer);
                    if m.is_empty() {
                        self.empfangen.remove(chat);
                    }
                }
            }
        }
        self.namen(chat, jetzt) != vorher
    }

    /// Names of the members typing in `chat` now, sorted.
    pub fn namen(&self, chat: &str, jetzt: u64) -> Vec<String> {
        let mut v: Vec<String> = self
            .empfangen
            .get(chat)
            .map(|m| {
                m.values()
                    .filter(|(_, bis)| *bis > jetzt)
                    .map(|(n, _)| n.clone())
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v.dedup();
        v
    }

    /// Records what the user does now (every input change).
    pub fn eingabe(&mut self, chat: &str, tippt: bool, jetzt: u64) {
        if !tippt && !self.eigene.contains_key(chat) {
            return;
        }
        let e = self.eigene.entry(chat.to_owned()).or_default();
        e.tippt = tippt;
        e.eingabe = jetzt;
    }

    /// The own signal that should go out now, if any (and records it as sent).
    pub fn senden_faellig(&mut self, chat: &str, jetzt: u64) -> Option<bool> {
        let e = self.eigene.get_mut(chat)?;
        if e.tippt && jetzt.saturating_sub(e.eingabe) >= LEERLAUF_MS {
            e.tippt = false;
        }
        if e.faellig_ab()? > jetzt {
            return None;
        }
        e.gesendet = Some((jetzt, e.tippt));
        Some(e.tippt)
    }

    /// The signal left only now (encrypting takes time): the gap to the next one counts from here, or the server would drop that one as too early.
    pub fn abgeschickt(&mut self, chat: &str, tippt: bool, jetzt: u64) {
        if let Some(Some((zeit, zustand))) = self.eigene.get_mut(chat).map(|e| &mut e.gesendet)
            && *zustand == tippt
        {
            *zeit = jetzt.max(*zeit);
        }
    }

    /// Milliseconds until [`Self::senden_faellig`] has to be asked again; `None` = nothing open.
    pub fn warten(&self, chat: &str, jetzt: u64) -> Option<u64> {
        let e = self.eigene.get(chat)?;
        let mut ab = e.faellig_ab()?;
        if e.tippt {
            ab = ab.min(e.eingabe + LEERLAUF_MS);
        }
        // Bounded, so a clock set back cannot stall the timer.
        Some(ab.saturating_sub(jetzt).min(AUFFRISCHEN_MS))
    }

    /// Forgets everything (lock).
    pub fn leeren(&mut self) {
        self.empfangen.clear();
        self.eigene.clear();
    }
}

impl Klient {
    pub(crate) fn jetzt_ms(&self) -> u64 {
        crate::beziehung::jetzt_ms()
            .saturating_add_signed(self.versatz.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// Applies received typing signals of a finished run and tells the UI; a start also gets a
    /// timer that reports the expiry.
    pub(crate) fn tippen_melden(&self, signale: Vec<(String, Option<Tippsignal>)>) {
        let jetzt = self.jetzt_ms();
        let mut geaendert = Vec::new();
        {
            let mut z = self.tippen.lock().unwrap_or_else(|e| e.into_inner());
            for (chat, s) in signale {
                let start = s.as_ref().is_some_and(|s| s.tippt);
                if z.anwenden(&chat, s, jetzt) || start {
                    geaendert.push((chat, start));
                }
            }
        }
        for (chat, start) in geaendert {
            if let Some(b) = &self.beobachter {
                b.tippen_geaendert(chat.clone());
            }
            if start && let Some(k) = self.selbst.upgrade() {
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(ABLAUF_MS + 50)).await;
                    k.ablauf_pruefen(&chat);
                });
            }
        }
    }

    /// Sends the own signal of `gruppe` that is due now, if any (never queued or stored). What
    /// is due is decided under the account lock, right before the dispatch: a caller that
    /// waited there sees the signal sent meanwhile and keeps the gap to it.
    async fn tippen_faelliges(&self, gruppe: &str) -> Ergebnis<()> {
        if !self.tippen_ist_faellig(gruppe) {
            return Ok(());
        }
        let ausstehend = mit_lauf!(self, l, {
            let jetzt = self.jetzt_ms();
            let faellig = self
                .tippen
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .senden_faellig(gruppe, jetzt);
            let mut a = None;
            if let Some(tippt) = faellig {
                a = steuerung::tippen_senden(&mut l, gruppe, tippt)
                    .await
                    .ok()
                    .flatten();
                let jetzt = self.jetzt_ms();
                self.tippen
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .abgeschickt(gruppe, tippt, jetzt);
            }
            Ok::<_, KlientFehler>(a)
        })?;
        // Neither the caller nor the timer waits for the relay's answer: a slow reply must not
        // delay the next refresh or stop. It is still read, so a dead socket is noticed.
        if let Some(a) = ausstehend
            && let Some(k) = self.selbst.upgrade()
        {
            tokio::spawn(async move {
                let _ = k.relais.antwort(a).await;
            });
        }
        Ok(())
    }

    fn tippen_ist_faellig(&self, gruppe: &str) -> bool {
        let jetzt = self.jetzt_ms();
        let z = self.tippen.lock().unwrap_or_else(|e| e.into_inner());
        z.warten(gruppe, jetzt) == Some(0)
    }

    /// Starts the timer that refreshes the start and sends a held-back change, unless one
    /// runs; it ends once nothing is open (stopped, idle, locked or switched off).
    fn tippen_takt(&self, gruppe: String) {
        {
            let mut z = self.tippen.lock().unwrap_or_else(|e| e.into_inner());
            match z.eigene.get_mut(&gruppe) {
                Some(e) if !e.takt && e.faellig_ab().is_some() => e.takt = true,
                _ => return,
            }
        }
        let schwach = self.selbst.clone();
        tokio::spawn(async move {
            loop {
                let Some(k) = schwach.upgrade() else { return };
                let warten = {
                    let jetzt = k.jetzt_ms();
                    let mut z = k.tippen.lock().unwrap_or_else(|e| e.into_inner());
                    let w = z.warten(&gruppe, jetzt);
                    if w.is_none()
                        && let Some(e) = z.eigene.get_mut(&gruppe)
                    {
                        e.takt = false;
                    }
                    w
                };
                drop(k);
                let Some(ms) = warten else { return };
                tokio::time::sleep(Duration::from_millis(ms.max(20))).await;
                let Some(k) = schwach.upgrade() else { return };
                // A closed socket is reopened here, without the account lock; the caller of
                // `tippen` never waits for it. Failed: the signal is dropped below.
                if k.tippen_ist_faellig(&gruppe) && !k.relais.ist_verbunden().await {
                    let _ = k.ohne_sperre_verbinden().await;
                }
                if k.tippen_faelliges(&gruppe).await.is_err() {
                    // Account locked: count the signal as dropped, so the timer does not spin.
                    let jetzt = k.jetzt_ms();
                    let mut z = k.tippen.lock().unwrap_or_else(|e| e.into_inner());
                    let _ = z.senden_faellig(&gruppe, jetzt);
                }
            }
        });
    }

    fn ablauf_pruefen(self: &Arc<Self>, chat: &str) {
        let jetzt = self.jetzt_ms();
        let abgelaufen = {
            let mut z = self.tippen.lock().unwrap_or_else(|e| e.into_inner());
            match z.empfangen.get_mut(chat) {
                Some(m) if m.values().any(|(_, bis)| *bis <= jetzt) => {
                    m.retain(|_, (_, bis)| *bis > jetzt);
                    true
                }
                _ => false,
            }
        };
        if abgelaufen && let Some(b) = &self.beobachter {
            b.tippen_geaendert(chat.to_owned());
        }
    }
}

#[uniffi::export(async_runtime = "tokio")]
impl Klient {
    /// The user is typing (`true`) or stopped / cleared the field (`false`) in chat `gruppe`.
    /// Call on every change of the input; the core throttles, repeats the start while typing
    /// goes on, sends a stop as soon as the throttle allows, sends nothing while read receipts
    /// are off and drops the signal when offline (never queued, never stored).
    pub async fn tippen(&self, gruppe: String, tippt: bool) -> Ergebnis<()> {
        if self.ist_attrappe() {
            return Ok(());
        }
        let jetzt = self.jetzt_ms();
        self.tippen
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .eingabe(&gruppe, tippt, jetzt);
        self.tippen_takt(gruppe.clone());
        if !self.relais.ist_verbunden().await {
            return Ok(()); // The timer connects and sends.
        }
        self.tippen_faelliges(&gruppe).await
    }

    /// Names of the members typing in chat `gruppe` right now (empty while read receipts are
    /// off); updated with the event `tippen_geaendert`.
    pub fn tippt_gerade(&self, gruppe: String) -> Vec<String> {
        self.tippen
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .namen(&gruppe, self.jetzt_ms())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(wer: &str, tippt: bool) -> Option<Tippsignal> {
        Some(Tippsignal {
            wer: wer.into(),
            name: wer.to_uppercase(),
            tippt,
        })
    }

    #[test]
    fn ablauf_und_stopp() {
        let mut z = Tippzustand::default();
        assert!(z.anwenden("c", s("a", true), 1_000));
        assert_eq!(z.namen("c", 1_000), vec!["A"]);
        assert_eq!(z.namen("c", 1_000 + ABLAUF_MS), Vec::<String>::new());
        assert!(z.anwenden("c", s("b", true), 2_000));
        assert!(z.anwenden("c", s("b", false), 2_100));
        assert_eq!(z.namen("c", 2_100), vec!["A"]);
        assert!(z.anwenden("c", None, 2_200));
        assert!(z.namen("c", 2_200).is_empty());
    }

    #[test]
    fn drosselung() {
        let mut z = Tippzustand::default();
        z.eingabe("c", false, 0);
        assert_eq!(z.senden_faellig("c", 0), None, "no stop without a start");
        assert_eq!(z.warten("c", 0), None);
        z.eingabe("c", true, 0);
        assert_eq!(z.senden_faellig("c", 0), Some(true));
        assert_eq!(z.senden_faellig("c", 1_000), None);
        // Refreshed without another input change.
        assert_eq!(z.warten("c", 1_000), Some(AUFFRISCHEN_MS - 1_000));
        assert_eq!(z.senden_faellig("c", AUFFRISCHEN_MS), Some(true));
        // A stop inside the gap waits for its end and goes out once.
        z.eingabe("c", false, 5_000);
        let ende = AUFFRISCHEN_MS + ABSTAND_MS;
        assert_eq!(z.senden_faellig("c", 5_000), None);
        assert_eq!(z.warten("c", 5_000), Some(ende - 5_000));
        assert_eq!(z.senden_faellig("c", ende), Some(false));
        assert_eq!(z.warten("c", ende), None);
        assert_eq!(z.senden_faellig("c", 20_000), None, "stop only once");
        // Typing on inside the gap cancels a held-back stop.
        z.eingabe("c", true, 30_000);
        assert_eq!(z.senden_faellig("c", 30_000), Some(true));
        z.eingabe("c", false, 30_500);
        z.eingabe("c", true, 31_000);
        assert_eq!(z.senden_faellig("c", 30_000 + ABSTAND_MS), None);
    }

    #[test]
    fn leerlauf_beendet_tippen() {
        let mut z = Tippzustand::default();
        z.eingabe("c", true, 0);
        for t in [0, 4_000, 8_000] {
            assert_eq!(z.senden_faellig("c", t), Some(true));
        }
        assert_eq!(z.senden_faellig("c", LEERLAUF_MS), None);
        assert_eq!(z.senden_faellig("c", 8_000 + ABSTAND_MS), Some(false));
        assert_eq!(z.warten("c", 12_000), None);
    }

    #[test]
    fn abstand_zaehlt_ab_dem_abschicken() {
        let mut z = Tippzustand::default();
        z.eingabe("c", true, 0);
        assert_eq!(z.senden_faellig("c", 0), Some(true));
        // Two seconds of waiting for the account lock.
        z.abgeschickt("c", true, 2_000);
        assert_eq!(z.senden_faellig("c", AUFFRISCHEN_MS), None);
        assert_eq!(z.senden_faellig("c", 2_000 + AUFFRISCHEN_MS), Some(true));
        // A stop is held back from there, too.
        z.abgeschickt("c", true, 7_000);
        z.eingabe("c", false, 7_100);
        assert_eq!(z.senden_faellig("c", 6_000 + ABSTAND_MS), None);
        assert_eq!(z.senden_faellig("c", 7_000 + ABSTAND_MS), Some(false));
    }
}
