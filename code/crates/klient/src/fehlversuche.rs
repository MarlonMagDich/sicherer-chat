//! Failed unlock attempts (AE-09 2).
//!
//! A small file next to the store (`fehlversuche.json`, readable while locked) counts wrong
//! passphrases. From the 5th failure on the next attempt waits 30 s, doubling per failure up to
//! one hour. Optionally (default off) the data on this device is wiped after a chosen number of
//! failures; the setting lives in the same file because it is needed while locked.
//!
//! The file is not secret and not authenticated: whoever can edit it can also copy the store and
//! guess offline, where only Argon2id slows them down. The counter guards the lock screen.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::Klient;
use crate::fehler::{Ergebnis, KlientFehler};

const DATEI: &str = "fehlversuche.json";
/// Failures without waiting.
pub const FREI: u32 = 4;
pub const ERSTE_WARTEZEIT_MS: u64 = 30_000;
pub const MAX_WARTEZEIT_MS: u64 = 3_600_000;
/// Allowed values for the wipe threshold.
pub const LOESCHEN_NACH: [u32; 3] = [5, 10, 20];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stand {
    pub anzahl: u32,
    /// Next attempt allowed from (ms since epoch).
    pub bis: u64,
    /// Wipe after this many failures; `None` = off.
    #[serde(default)]
    pub loeschen_nach: Option<u32>,
}

fn pfad(verzeichnis: &Path) -> PathBuf {
    verzeichnis.join(DATEI)
}

pub fn lesen(verzeichnis: &Path) -> Stand {
    std::fs::read(pfad(verzeichnis))
        .ok()
        .and_then(|d| serde_json::from_slice(&d).ok())
        .unwrap_or_default()
}

fn schreiben(verzeichnis: &Path, s: &Stand) -> Ergebnis<()> {
    let d = serde_json::to_vec(s).map_err(|_| KlientFehler::intern("json"))?;
    crate::entsperren::atomar_schreiben(&pfad(verzeichnis), &d)
}

pub fn loeschen(verzeichnis: &Path) {
    let _ = std::fs::remove_file(pfad(verzeichnis));
}

/// Waiting time after `anzahl` failures.
pub fn wartezeit(anzahl: u32) -> u64 {
    if anzahl <= FREI {
        return 0;
    }
    let stufe = (anzahl - FREI - 1).min(20);
    (ERSTE_WARTEZEIT_MS << stufe).min(MAX_WARTEZEIT_MS)
}

/// „30 Sekunden“, „2 Minuten“, „1 Stunde“ (rounded up).
pub fn warte_text(ms: u64) -> String {
    let s = ms.div_ceil(1000);
    if s < 60 {
        return format!("{s} {}", if s == 1 { "Sekunde" } else { "Sekunden" });
    }
    let m = s.div_ceil(60);
    if m < 60 {
        return format!("{m} {}", if m == 1 { "Minute" } else { "Minuten" });
    }
    let h = m.div_ceil(60);
    format!("{h} {}", if h == 1 { "Stunde" } else { "Stunden" })
}

/// Lock screen state.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FehlversucheAnsicht {
    pub anzahl: u32,
    /// Remaining wait before the next attempt (0 = now).
    pub warten_ms: u64,
    pub loeschen_nach: Option<u32>,
    /// German hint for the lock screen, empty when there is nothing to say.
    pub hinweis: String,
}

fn ansicht(s: &Stand, jetzt: u64) -> FehlversucheAnsicht {
    let warten_ms = s.bis.saturating_sub(jetzt);
    let mut hinweis = Vec::new();
    if warten_ms > 0 {
        hinweis.push(format!(
            "Zu viele Fehlversuche. Versuche es in {} wieder.",
            warte_text(warten_ms)
        ));
    }
    if let Some(x) = s.loeschen_nach
        && s.anzahl > 0
    {
        let rest = x.saturating_sub(s.anzahl);
        hinweis.push(if rest == 1 {
            "Beim nächsten Fehlversuch werden alle Daten auf diesem Gerät gelöscht.".to_owned()
        } else {
            format!(
                "Nach {rest} weiteren Fehlversuchen werden alle Daten auf diesem Gerät gelöscht."
            )
        });
    }
    FehlversucheAnsicht {
        anzahl: s.anzahl,
        warten_ms,
        loeschen_nach: s.loeschen_nach,
        hinweis: hinweis.join(" "),
    }
}

impl Klient {
    pub(crate) fn uhr_ms(&self) -> u64 {
        let v = self.versatz.load(std::sync::atomic::Ordering::Relaxed);
        crate::beziehung::jetzt_ms().saturating_add_signed(v)
    }

    /// Refuses while a waiting time runs.
    pub(crate) fn versuch_erlaubt(&self) -> Ergebnis<()> {
        let a = ansicht(&lesen(&self.verzeichnis), self.uhr_ms());
        if a.warten_ms > 0 {
            return Err(KlientFehler::entsperren(&format!(
                "Zu viele Fehlversuche. Versuche es in {} wieder.",
                warte_text(a.warten_ms)
            )));
        }
        Ok(())
    }

    /// Counts a wrong passphrase; wipes when the threshold is reached. Returns the error to show.
    pub(crate) fn fehlversuch(&self, f: KlientFehler) -> KlientFehler {
        let mut s = lesen(&self.verzeichnis);
        s.anzahl = s.anzahl.saturating_add(1);
        s.bis = self.uhr_ms() + wartezeit(s.anzahl);
        if s.loeschen_nach.is_some_and(|x| s.anzahl >= x) {
            self.dateien_loeschen();
            return KlientFehler::entsperren(
                "Zu viele Fehlversuche. Alle Daten auf diesem Gerät wurden gelöscht.",
            );
        }
        if schreiben(&self.verzeichnis, &s).is_err() {
            return f;
        }
        let a = ansicht(&s, self.uhr_ms());
        if a.hinweis.is_empty() {
            f
        } else {
            KlientFehler::entsperren(&format!("{} {}", f.text(), a.hinweis))
        }
    }

    /// Successful unlock: counter back to zero (the setting stays).
    pub(crate) fn fehlversuche_zuruecksetzen(&self) {
        let s = lesen(&self.verzeichnis);
        if s.anzahl > 0 || s.bis > 0 {
            let _ = schreiben(
                &self.verzeichnis,
                &Stand {
                    loeschen_nach: s.loeschen_nach,
                    ..Stand::default()
                },
            );
        }
    }
}

#[uniffi::export(async_runtime = "tokio")]
impl Klient {
    /// Failed attempts for the lock screen (also while locked).
    pub fn fehlversuche(&self) -> FehlversucheAnsicht {
        ansicht(&lesen(&self.verzeichnis), self.uhr_ms())
    }

    /// Wipe after `anzahl` failures (5, 10 or 20) or off (`None`); unlocked only.
    pub async fn fehlversuche_loeschen_setzen(
        self: Arc<Self>,
        anzahl: Option<u32>,
    ) -> Ergebnis<()> {
        drop(self.offen().await?);
        if anzahl.is_some_and(|a| !LOESCHEN_NACH.contains(&a)) {
            return Err(KlientFehler::eingabe(
                "Diese Einstellung ist nicht erlaubt.",
            ));
        }
        let mut s = lesen(&self.verzeichnis);
        s.loeschen_nach = anzahl;
        schreiben(&self.verzeichnis, &s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wartezeiten() {
        assert_eq!(
            (1..=12).map(wartezeit).collect::<Vec<_>>(),
            vec![
                0, 0, 0, 0, 30_000, 60_000, 120_000, 240_000, 480_000, 960_000, 1_920_000,
                3_600_000
            ]
        );
        assert_eq!(wartezeit(u32::MAX), MAX_WARTEZEIT_MS);
        assert_eq!(warte_text(1), "1 Sekunde");
        assert_eq!(warte_text(30_000), "30 Sekunden");
        assert_eq!(warte_text(60_001), "2 Minuten");
        assert_eq!(warte_text(3_600_000), "1 Stunde");
    }

    #[test]
    fn hinweise() {
        let s = Stand {
            anzahl: 8,
            bis: 1000 + 60_000,
            loeschen_nach: Some(10),
        };
        assert_eq!(
            ansicht(&s, 1000).hinweis,
            "Zu viele Fehlversuche. Versuche es in 1 Minute wieder. \
             Nach 2 weiteren Fehlversuchen werden alle Daten auf diesem Gerät gelöscht."
        );
        let s = Stand {
            anzahl: 9,
            bis: 0,
            loeschen_nach: Some(10),
        };
        assert_eq!(
            ansicht(&s, 5).hinweis,
            "Beim nächsten Fehlversuch werden alle Daten auf diesem Gerät gelöscht."
        );
        assert_eq!(ansicht(&Stand::default(), 5).hinweis, "");
    }
}
