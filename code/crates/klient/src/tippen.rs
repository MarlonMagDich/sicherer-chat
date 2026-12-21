//! Typing indicator (R-35, D-40, AE-23): memory only, never stored. Incoming `tippt` signals
//! (ephemeral relay, `nachrichten::steuerung`) mark a member as typing for [`ABLAUF_MS`]; a stop
//! signal, a message from that member or the switch turning off ends it earlier. Outgoing
//! signals are throttled to one per [`ABSTAND_MS`] per chat (the server allows ~1 per 3 s and
//! drops the rest); while typing the start is repeated every [`AUFFRISCHEN_MS`] so the other
//! side's expiry does not hide it.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use crate::Klient;
use crate::fehler::{Ergebnis, KlientFehler};
use crate::nachrichten::{mit_lauf, steuerung};

/// A typing state expires after 6 s without a new start.
pub const ABLAUF_MS: u64 = 6_000;
/// Minimum gap between two own signals in one chat.
pub const ABSTAND_MS: u64 = 3_000;
/// Repeat the start while typing.
pub const AUFFRISCHEN_MS: u64 = 4_000;

/// One received typing signal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tippsignal {
    /// Account identity of the sender (base64url).
    pub wer: String,
    /// Display name (contact name or group member name).
    pub name: String,
    pub tippt: bool,
}

#[derive(Default)]
pub struct Tippzustand {
    /// Chat → sender identity → (name, typing until ms).
    empfangen: HashMap<String, HashMap<String, (String, u64)>>,
    /// Chat → (time, state) of the last own signal.
    gesendet: HashMap<String, (u64, bool)>,
}

impl Tippzustand {
    /// Applies a signal (`None` = clear the chat). True if the visible state changed.
    pub fn anwenden(&mut self, chat: &str, s: Option<Tippsignal>, jetzt: u64) -> bool {
        let vorher = self.namen(chat, jetzt);
        match s {
            None => {
                self.empfangen.remove(chat);
                self.gesendet.remove(chat);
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

    /// Whether an own signal `tippt` should go out now (and records it if so).
    pub fn senden_faellig(&mut self, chat: &str, tippt: bool, jetzt: u64) -> bool {
        let faellig = match self.gesendet.get(chat) {
            None => tippt,
            Some(&(zeit, zustand)) => {
                let abstand = jetzt.saturating_sub(zeit);
                abstand >= ABSTAND_MS && (tippt != zustand || (tippt && abstand >= AUFFRISCHEN_MS))
            }
        };
        if faellig {
            self.gesendet.insert(chat.to_owned(), (jetzt, tippt));
        }
        faellig
    }

    /// Forgets everything (lock).
    pub fn leeren(&mut self) {
        self.empfangen.clear();
        self.gesendet.clear();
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
    /// Call on every change of the input; the core throttles, sends nothing while read
    /// receipts are off and drops the signal when offline (never queued, never stored).
    pub async fn tippen(&self, gruppe: String, tippt: bool) -> Ergebnis<()> {
        if self.ist_attrappe() {
            return Ok(());
        }
        let jetzt = self.jetzt_ms();
        let faellig = self
            .tippen
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .senden_faellig(&gruppe, tippt, jetzt);
        if !faellig {
            return Ok(());
        }
        let ausstehend = mit_lauf!(self, l, {
            Ok::<_, KlientFehler>(
                steuerung::tippen_senden(&mut l, &gruppe, tippt)
                    .await
                    .ok()
                    .flatten(),
            )
        })?;
        // The relay's answer is awaited without the account lock.
        if let Some(a) = ausstehend {
            let _ = self.relais.antwort(a).await;
        }
        Ok(())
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
        assert!(!z.senden_faellig("c", false, 0), "no stop without a start");
        assert!(z.senden_faellig("c", true, 0));
        assert!(!z.senden_faellig("c", true, 1_000));
        assert!(
            !z.senden_faellig("c", false, 2_999),
            "stop within 3 s is dropped"
        );
        assert!(!z.senden_faellig("c", true, 3_500), "no refresh before 4 s");
        assert!(z.senden_faellig("c", true, AUFFRISCHEN_MS));
        assert!(z.senden_faellig("c", false, AUFFRISCHEN_MS + ABSTAND_MS));
        assert!(!z.senden_faellig("c", false, 20_000), "stop only once");
    }
}
