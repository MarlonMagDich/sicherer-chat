//! Auto-lock (port of `web/src/lib/sperre.ts` for native apps): the app reports background and
//! foreground; after the chosen time in the background (sofort / 1 / 5 / 15 min) the core locks.
//! A timer locks even if the app is never resumed. Locking wipes every key the core holds
//! ([`Entsperrt::wischen`]) and closes the database.

use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

use crate::konto::Kontodaten;
use crate::sitzung::Serversitzung;
use crate::tresor::{Speicherschluessel, Tresor};

/// How long the app may stay in the background before it locks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum Sperrzeit {
    Sofort,
    Minute1,
    Minuten5,
    #[default]
    Minuten15,
}

impl Sperrzeit {
    pub fn dauer(self) -> Duration {
        Duration::from_secs(match self {
            Self::Sofort => 0,
            Self::Minute1 => 60,
            Self::Minuten5 => 300,
            Self::Minuten15 => 900,
        })
    }
}

/// A moment on both clocks. The monotonic clock stops while an iPhone sleeps, the wall clock can
/// be set back by the user; the elapsed time is the larger of the two, so neither delays a lock.
#[derive(Debug, Clone, Copy)]
pub struct Zeitpunkt {
    pub mono: Instant,
    pub wand: SystemTime,
}

impl Zeitpunkt {
    pub fn jetzt() -> Self {
        Self {
            mono: Instant::now(),
            wand: SystemTime::now(),
        }
    }

    /// Time since `frueher` (larger of both clocks).
    pub fn seit(&self, frueher: &Zeitpunkt) -> Duration {
        let mono = self.mono.saturating_duration_since(frueher.mono);
        let wand = self.wand.duration_since(frueher.wand).unwrap_or_default();
        mono.max(wand)
    }

    /// Later moment (tests).
    pub fn plus(&self, d: Duration) -> Self {
        Self {
            mono: self.mono + d,
            wand: self.wand + d,
        }
    }
}

/// Background bookkeeping. Each background phase gets a generation number; a timer only locks
/// if its generation is still the current background phase.
#[derive(Debug, Default)]
pub struct Sperre {
    zeit: Sperrzeit,
    hintergrund_seit: Option<Zeitpunkt>,
    generation: u64,
}

impl Sperre {
    pub fn neu(zeit: Sperrzeit) -> Self {
        Self {
            zeit,
            ..Self::default()
        }
    }

    pub fn zeit(&self) -> Sperrzeit {
        self.zeit
    }

    pub fn setzen(&mut self, zeit: Sperrzeit) {
        self.zeit = zeit;
    }

    /// App went to the background: generation and delay for the lock timer.
    pub fn hintergrund(&mut self, jetzt: Zeitpunkt) -> (u64, Duration) {
        self.generation += 1;
        self.hintergrund_seit.get_or_insert(jetzt);
        (self.generation, self.zeit.dauer())
    }

    /// App is in the foreground again: true if the lock is due (the timer may not have run,
    /// e.g. while the process was suspended).
    pub fn vordergrund(&mut self, jetzt: Zeitpunkt) -> bool {
        self.generation += 1;
        match self.hintergrund_seit.take() {
            Some(seit) => jetzt.seit(&seit) >= self.zeit.dauer(),
            None => false,
        }
    }

    /// Whether background phase `g` still lasts.
    pub fn gilt(&self, g: u64) -> bool {
        g == self.generation && self.hintergrund_seit.is_some()
    }

    /// In the background for longer than the lock time (whatever the timer did).
    pub fn ueberfaellig(&self, jetzt: Zeitpunkt) -> bool {
        self.faellig(self.generation, jetzt)
    }

    /// Timer of generation `g` fired: true if still in that background phase and due.
    pub fn faellig(&self, g: u64, jetzt: Zeitpunkt) -> bool {
        g == self.generation
            && self
                .hintergrund_seit
                .is_some_and(|s| jetzt.seit(&s) >= self.zeit.dauer())
    }
}

/// Everything that exists only while unlocked. Dropping it after [`Self::wischen`] leaves no key
/// of the core in memory: store key and tokens are overwritten, the database is closed and the
/// crypto session (account and device keys zeroize on drop in `kern`) is dropped.
pub struct Entsperrt {
    pub tresor: Tresor,
    pub schluessel: Speicherschluessel,
    pub kern: kern::sitzung::Sitzung,
    pub daten: Kontodaten,
    pub server: Serversitzung,
    /// The server answered the login with a valid wipe command of this account (the device was
    /// removed from another own device, BA-21 T06); the next run wipes.
    pub fernloeschen: bool,
}

impl Entsperrt {
    /// Overwrites key material in place (before the drop closes DB and session).
    pub fn wischen(&mut self) {
        self.schluessel.wischen();
        self.server.wischen();
        self.daten.wischen();
    }
}

/// Locks: takes the unlocked state, wipes it and drops it.
pub fn sperren(zustand: &mut Option<Entsperrt>) -> bool {
    match zustand.take() {
        Some(mut e) => {
            e.wischen();
            drop(e);
            true
        }
        None => false,
    }
}

impl Speicherschluessel {
    /// Overwrites the key with zeros (also done on drop).
    pub fn wischen(&mut self) {
        self.bytes_mut().zeroize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zeiten_und_generationen() {
        let t0 = Zeitpunkt::jetzt();
        let mut s = Sperre::neu(Sperrzeit::Minute1);
        let (g, d) = s.hintergrund(t0);
        assert_eq!(d, Duration::from_secs(60));
        assert!(!s.faellig(g, t0.plus(Duration::from_secs(59))));
        assert!(s.faellig(g, t0.plus(Duration::from_secs(60))));
        // Back in front within the time: no lock, the old timer is void.
        assert!(!s.vordergrund(t0.plus(Duration::from_secs(30))));
        assert!(!s.faellig(g, t0.plus(Duration::from_secs(120))));
        // Suspended process: the timer never ran, foreground decides.
        s.hintergrund(t0.plus(Duration::from_secs(200)));
        assert!(s.vordergrund(t0.plus(Duration::from_secs(300))));
        // Sofort: due at once.
        s.setzen(Sperrzeit::Sofort);
        let (g, d) = s.hintergrund(t0);
        assert_eq!(d, Duration::ZERO);
        assert!(s.faellig(g, t0));
        assert_eq!(Sperrzeit::Minuten5.dauer().as_secs(), 300);
        // Device slept (monotonic clock stood still), wall clock moved on: lock is due.
        let mut s = Sperre::neu(Sperrzeit::Minute1);
        s.hintergrund(t0);
        let geschlafen = Zeitpunkt {
            mono: t0.mono,
            wand: t0.wand + Duration::from_secs(600),
        };
        assert!(s.vordergrund(geschlafen));
        assert_eq!(Sperrzeit::default(), Sperrzeit::Minuten15);
    }

    #[test]
    fn wischen_ueberschreibt_schluessel() {
        let mut k = Speicherschluessel::neu().unwrap();
        assert_ne!(k.bytes(), &[0u8; 32]);
        k.wischen();
        assert_eq!(k.bytes(), &[0u8; 32]);
    }
}
