//! Finishing the outbox after the app went to the background (FE-13, D-46): what is queued or
//! still uploading goes out within a time limit given by the platform; only then the core locks
//! (lock time „sofort“), closes the relay and lets Tor rest. What does not make it is retried
//! by the platform while unlocked, else the app tells the user with a content-free notification.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use tokio::time::Instant;

use crate::Klient;
use crate::fehler::{Ergebnis, KlientFehler};
use crate::nachrichten::{chat_laden, mit_lauf, senden, teilnahme};

/// Exists (empty) while a message waits in the background: readable while locked and after the
/// process was killed.
const VERMERK: &str = "ausgang-offen";
/// Pause between two attempts; doubles up to [`PAUSE_MAX`].
const PAUSE: Duration = Duration::from_millis(250);
const PAUSE_MAX: Duration = Duration::from_secs(4);

/// What the platform does after [`Klient::hintergrund`] or [`Klient::ausgang_nachholen`].
#[derive(uniffi::Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ausgangsende {
    /// Nothing left, or the app is in the foreground again.
    Fertig,
    /// Something is left and the core is unlocked: call `ausgang_nachholen` later.
    Spaeter,
    /// A message is left and cannot go out without the user: show the notification.
    Melden,
}

/// Whether a message of the store in `verzeichnis` still waits (also while locked, no core needed).
#[uniffi::export]
pub fn ausgang_offen(verzeichnis: String) -> bool {
    Path::new(&verzeichnis).join(VERMERK).exists()
}

pub(crate) fn vermerk_loeschen(verzeichnis: &Path) {
    let _ = std::fs::remove_file(verzeichnis.join(VERMERK));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Rest {
    Leer,
    /// Only control messages (receipts, sync): retried, but no reason to notify the user.
    Steuer,
    Nachrichten,
}

/// Counts up while it lives (also when a call is dropped).
pub(crate) struct Zaehler<'a>(&'a AtomicU32);

impl<'a> Zaehler<'a> {
    pub(crate) fn neu(z: &'a AtomicU32) -> Self {
        z.fetch_add(1, Ordering::SeqCst);
        Self(z)
    }
}

impl Drop for Zaehler<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Klient {
    /// Background work begins: network allowed, Tor awake. While one lives, nobody else closes
    /// the relay; the last one calls [`Self::ruhen`].
    pub(crate) fn hintergrundarbeit(&self) -> Zaehler<'_> {
        let z = Zaehler::neu(&self.hintergrundarbeiten);
        self.api.anhalten(false);
        self.tor_ruhen(false);
        z
    }

    /// End of background work: no open or half-open relay socket stays (else the server counts
    /// the device as online and sends no push, FE-11), Tor rests. `halt`: also ends requests
    /// still under way and keeps retries from connecting until the next call that may.
    pub(crate) async fn ruhen(&self, halt: bool) {
        if self.im_vordergrund() || self.hintergrundarbeiten.load(Ordering::SeqCst) > 0 {
            return;
        }
        if halt {
            self.api.anhalten(true);
        }
        self.relais.sperren().await;
        self.tor_ruhen(true);
        // Back in the foreground meanwhile: undo.
        if self.im_vordergrund() {
            self.api.anhalten(false);
            self.tor_ruhen(false);
            let _ = self.ohne_sperre_verbinden().await;
        }
    }

    fn laufende_ausgaenge(&self) -> Vec<String> {
        self.ausgang_laeuft
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .cloned()
            .collect()
    }

    fn laedt_hoch(&self) -> bool {
        self.uploads.load(Ordering::SeqCst) > 0
    }

    fn vermerken(&self, offen: bool) {
        if offen {
            let _ = std::fs::write(self.verzeichnis.join(VERMERK), b"");
        } else {
            vermerk_loeschen(&self.verzeichnis);
        }
    }

    /// What can go out now and in which chats (not: paused, ended or broken ones).
    async fn ausgang_lesen(&self) -> Ergebnis<(Rest, Vec<String>)> {
        mit_lauf!(self, l, {
            let mut rest = Rest::Leer;
            let mut chats = Vec::new();
            for g in teilnahme::alle_chats(l.e)? {
                let c = chat_laden(&l, &g)?;
                let t = teilnahme::teilnahme(l.e, &g)?;
                let ruht = t.pausiert || c.beendet || c.gestoert;
                if !senden::hat_ausgang(&l, &c, &t)? || (ruht && c.welcome_ausgang.is_empty()) {
                    continue;
                }
                rest = rest.max(if !ruht && c.nachrichten.iter().any(senden::wartet) {
                    Rest::Nachrichten
                } else {
                    Rest::Steuer
                });
                chats.push(g);
            }
            Ok::<_, KlientFehler>((rest, chats))
        })
    }

    /// Whether chat `gruppe` still has something that can go out (false while locked).
    pub(crate) async fn ausgang_wartet(&self, gruppe: &str) -> bool {
        matches!(self.ausgang_lesen().await, Ok((_, chats)) if chats.iter().any(|g| g == gruppe))
    }

    /// Sends until nothing is left, `frist` is over or `weiter` ends it. Returns what is left and
    /// whether it ended by itself (false: requests may still be under way).
    async fn ausgang_leeren(&self, frist: Duration, weiter: impl Fn() -> bool) -> (Rest, bool) {
        let ende = Instant::now() + frist;
        let mut letzter = None;
        let mut pause = Duration::ZERO;
        while weiter() {
            // A running upload or fetch holds the account lock: this waits for it.
            let (rest, chats) = match tokio::time::timeout_at(ende, self.ausgang_lesen()).await {
                Ok(Ok(r)) => r,
                // Locked meanwhile.
                Ok(Err(_)) => return (letzter.unwrap_or(Rest::Leer), true),
                Err(_) => {
                    let unterwegs = self.laedt_hoch() || !self.laufende_ausgaenge().is_empty();
                    let rest = letzter.unwrap_or(if unterwegs {
                        Rest::Nachrichten
                    } else {
                        Rest::Leer
                    });
                    self.vermerken(rest == Rest::Nachrichten);
                    return (rest, false);
                }
            };
            letzter = Some(rest);
            self.vermerken(rest == Rest::Nachrichten);
            let laufend = self.laufende_ausgaenge();
            if rest == Rest::Leer && laufend.is_empty() && !self.laedt_hoch() {
                return (rest, true);
            }
            if Instant::now() >= ende {
                return (rest, false);
            }
            if laufend.is_empty() {
                // The last attempt left something: not again at once.
                tokio::time::sleep_until(ende.min(Instant::now() + pause)).await;
                pause = (pause * 2).clamp(PAUSE, PAUSE_MAX);
            }
            for g in chats.into_iter().filter(|g| !laufend.contains(g)) {
                self.ausgang_anstossen(g);
            }
            while weiter() && Instant::now() < ende && !self.laufende_ausgaenge().is_empty() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            // Leaves the lock to others; after `ende` the next read decides what is left.
            tokio::time::sleep(Duration::from_millis(20)).await;
            if Instant::now() >= ende {
                let kurz = Duration::from_millis(200);
                let rest = match tokio::time::timeout(kurz, self.ausgang_lesen()).await {
                    Ok(Ok((r, _))) => r,
                    _ => rest,
                };
                self.vermerken(rest == Rest::Nachrichten);
                return (rest, rest == Rest::Leer && !self.laedt_hoch());
            }
        }
        (Rest::Leer, true)
    }

    fn vermerkt(&self) -> bool {
        self.verzeichnis.join(VERMERK).exists()
    }

    fn ende_gesperrt(&self) -> Ausgangsende {
        if !self.ist_attrappe() && self.vermerkt() {
            Ausgangsende::Melden
        } else {
            Ausgangsende::Fertig
        }
    }

    /// After a fetch, which sends too: the note may be out of date.
    pub(crate) async fn vermerk_auffrischen(&self) {
        if self.vermerkt()
            && let Ok((rest, _)) = self.ausgang_lesen().await
        {
            self.vermerken(rest == Rest::Nachrichten);
        }
    }

    async fn ausgangsende(&self, rest: Rest, upload_abgebrochen: bool) -> Ausgangsende {
        if upload_abgebrochen {
            // Not in the queue: no retry can send it.
            return Ausgangsende::Melden;
        }
        match rest {
            Rest::Leer => Ausgangsende::Fertig,
            _ if self.ist_offen().await => Ausgangsende::Spaeter,
            Rest::Nachrichten => Ausgangsende::Melden,
            Rest::Steuer => Ausgangsende::Fertig,
        }
    }

    /// [`Klient::hintergrund`] after the bookkeeping of the lock timer: background phase
    /// `phase`; `sofort` = locks as soon as the outbox is done.
    pub(crate) async fn hintergrund_abschliessen(
        self: &Arc<Self>,
        phase: u64,
        sofort: bool,
        frist: Duration,
    ) -> Ausgangsende {
        let gilt = || self.sperre.lock().expect("sperre").gilt(phase);
        // A busy account is an open one; never wait for it here.
        let offen =
            !self.ist_attrappe() && !matches!(self.zustand.try_lock(), Ok(z) if z.is_none());
        if !offen {
            if sofort {
                self.sperren().await;
            }
            self.ruhen(false).await;
            // Opened and closed without unlocking: the message still waits.
            return self.ende_gesperrt();
        }
        if sofort && let Some(b) = &self.beobachter {
            // The lock screen comes at once, the keys go when the outbox is done.
            b.gesperrt();
        }
        let arbeit = self.hintergrundarbeit();
        let (rest, fertig) = self.ausgang_leeren(frist, gilt).await;
        let upload = !fertig && self.laedt_hoch();
        if !gilt() {
            return Ausgangsende::Fertig;
        }
        if sofort {
            self.sperren().await;
        }
        drop(arbeit);
        self.ruhen(!fertig).await;
        self.ausgangsende(rest, upload).await
    }
}

#[uniffi::export(async_runtime = "tokio")]
impl Klient {
    /// Another attempt in the background, at most `hoechstens_s` seconds (after
    /// [`Ausgangsende::Spaeter`]). Locked: only tells whether a message still waits.
    pub async fn ausgang_nachholen(&self, hoechstens_s: u32) -> Ausgangsende {
        let faellig = self
            .sperre
            .lock()
            .expect("sperre")
            .ueberfaellig(crate::sperre::Zeitpunkt::jetzt());
        if faellig && self.ist_offen().await {
            // The timer stood still while the process was suspended.
            self.sperren().await;
            if let Some(b) = &self.beobachter {
                b.gesperrt();
            }
        }
        if self.ist_attrappe() {
            return Ausgangsende::Fertig;
        }
        if !self.ist_offen().await {
            return self.ende_gesperrt();
        }
        if self.im_vordergrund() {
            return Ausgangsende::Fertig;
        }
        let arbeit = self.hintergrundarbeit();
        let frist = Duration::from_secs(hoechstens_s.into());
        let (rest, fertig) = self.ausgang_leeren(frist, || !self.im_vordergrund()).await;
        let upload = !fertig && self.laedt_hoch();
        drop(arbeit);
        if self.im_vordergrund() {
            return Ausgangsende::Fertig;
        }
        self.ruhen(!fertig).await;
        self.ausgangsende(rest, upload).await
    }
}
