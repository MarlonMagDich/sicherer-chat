//! Transport choice (BA-20, D-26): Tor by default, the direct connection only when the user
//! switched „Über Tor verbinden“ off or confirmed „Ohne Tor verbinden“ for this run after a Tor
//! failure. Never a silent fallback: while Tor is chosen, every request goes through Tor and a
//! Tor failure is returned as is.
//!
//! The choice is per device and needed before unlock, so it lives in plain `netz.json` in the
//! store directory (it reveals only that Tor is used, which the device shows anyway):
//! `tor` = the user's explicit choice (`null` = never chosen), `server_standard` = the server's
//! default from `GET /api/app` (rollback flag `CHAT_TOR_STANDARD`), applied while `tor` is null.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use super::{Anfrage, Antwort, Direkt, Kanal, Tor, Transport, Zukunft};
use crate::fehler::{Ergebnis, KlientFehler};

/// Contents of `netz.json`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Netzwahl {
    #[serde(default)]
    pub tor: Option<bool>,
    #[serde(default)]
    pub server_standard: Option<bool>,
}

impl Netzwahl {
    /// Tor on? The user's choice wins; otherwise the server's default; otherwise on (D-26).
    pub fn tor_an(&self) -> bool {
        self.tor.or(self.server_standard).unwrap_or(true)
    }
}

pub fn pfad(verzeichnis: &Path) -> PathBuf {
    verzeichnis.join("netz.json")
}

/// Direct transport plus optional Tor; picks per request.
pub struct Wahl {
    direkt: Direkt,
    tor: Option<Arc<Tor>>,
    datei: PathBuf,
    wahl: Mutex<Netzwahl>,
    /// Server default as read at start; a new flag only applies at the next start, so the
    /// server can never switch a running session off Tor (D-26, no silent fallback).
    server_standard_lauf: Option<bool>,
    /// „Ohne Tor verbinden“ confirmed after a Tor failure; this run only.
    einmal_direkt: AtomicBool,
}

impl Wahl {
    pub fn neu(direkt: Direkt, tor: Option<Arc<Tor>>, verzeichnis: &Path) -> Self {
        let datei = pfad(verzeichnis);
        let wahl = std::fs::read(&datei)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let wahl: Netzwahl = wahl;
        Self {
            direkt,
            tor,
            datei,
            server_standard_lauf: wahl.server_standard,
            wahl: Mutex::new(wahl),
            einmal_direkt: AtomicBool::new(false),
        }
    }

    pub fn netzwahl(&self) -> Netzwahl {
        *self.wahl.lock().expect("netzwahl")
    }

    /// The Tor transport if requests currently go through Tor.
    pub fn tor_aktiv(&self) -> Option<&Arc<Tor>> {
        let w = self.netzwahl();
        let lauf = Netzwahl {
            tor: w.tor,
            server_standard: self.server_standard_lauf,
        };
        let an = lauf.tor_an() && !self.einmal_direkt.load(Ordering::SeqCst);
        self.tor.as_ref().filter(|_| an)
    }

    pub fn tor(&self) -> Option<&Arc<Tor>> {
        self.tor.as_ref()
    }

    /// Read-modify-write of `netz.json` under the mutex (no lost updates between the
    /// user's choice and the server flag).
    fn aendern(&self, f: impl FnOnce(&mut Netzwahl) -> bool) -> Ergebnis<()> {
        let mut g = self.wahl.lock().expect("netzwahl");
        let mut w = *g;
        if !f(&mut w) {
            return Ok(());
        }
        self.schreiben(&w)?;
        *g = w;
        Ok(())
    }

    fn schreiben(&self, w: &Netzwahl) -> Ergebnis<()> {
        let json = serde_json::to_vec(&w).map_err(|_| KlientFehler::intern("netz.json"))?;
        let neu = self.datei.with_extension("json.neu");
        std::fs::write(&neu, json).map_err(|_| KlientFehler::intern("netz.json"))?;
        std::fs::rename(&neu, &self.datei).map_err(|_| KlientFehler::intern("netz.json"))?;
        Ok(())
    }

    /// The user's setting „Über Tor verbinden“. Switching it on also ends a confirmed
    /// direct connection of this run.
    pub fn tor_einstellen(&self, an: bool) -> Ergebnis<()> {
        self.aendern(|w| {
            w.tor = Some(an);
            true
        })?;
        if an {
            self.einmal_direkt.store(false, Ordering::SeqCst);
        }
        Ok(())
    }

    /// The user confirmed „Ohne Tor verbinden“ after a Tor failure (this run only).
    pub fn ohne_tor_bestaetigt(&self) {
        self.einmal_direkt.store(true, Ordering::SeqCst);
    }

    /// Server default from `GET /api/app`: stored, applied only at the next start and only
    /// while the user never chose.
    pub fn server_standard_setzen(&self, an: bool) -> Ergebnis<()> {
        self.aendern(|w| {
            let neu = w.server_standard != Some(an);
            w.server_standard = Some(an);
            neu
        })
    }
}

impl Transport for Wahl {
    fn senden(&self, a: Anfrage) -> Zukunft<'_, Ergebnis<Antwort>> {
        match self.tor_aktiv() {
            Some(t) => t.senden(a),
            None => self.direkt.senden(a),
        }
    }

    fn kanal(&self, pfad: &str) -> Zukunft<'_, Ergebnis<Box<dyn Kanal>>> {
        match self.tor_aktiv() {
            Some(t) => t.kanal(pfad),
            None => self.direkt.kanal(pfad),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONION: &str = "zq3t42sqseby7yya6yag4jkbx3w2dbkuvlwfxwslgs6tebhsemizvvad.onion";

    fn wahl(d: &Path) -> Wahl {
        let tor = Arc::new(Tor::neu(ONION, d, None).unwrap());
        Wahl::neu(Direkt::neu("http://127.0.0.1:9").unwrap(), Some(tor), d)
    }

    #[test]
    fn standard_an_und_vorrang() {
        assert!(Netzwahl::default().tor_an());
        let server_aus = Netzwahl {
            tor: None,
            server_standard: Some(false),
        };
        assert!(!server_aus.tor_an());
        let nutzer_an = Netzwahl {
            tor: Some(true),
            ..server_aus
        };
        assert!(nutzer_an.tor_an());
    }

    #[test]
    fn bestaetigung_nur_fuer_diesen_lauf_und_einstellung_bleibt() {
        let d = tempfile::tempdir().unwrap();
        let w = wahl(d.path());
        assert!(w.tor_aktiv().is_some());
        w.ohne_tor_bestaetigt();
        assert!(w.tor_aktiv().is_none());
        // next start: Tor again (the confirmation is not stored)
        assert!(wahl(d.path()).tor_aktiv().is_some());
        // switching on ends the confirmed direct connection
        w.tor_einstellen(true).unwrap();
        assert!(w.tor_aktiv().is_some());
        w.tor_einstellen(false).unwrap();
        assert!(w.tor_aktiv().is_none());
        assert!(wahl(d.path()).tor_aktiv().is_none());
        // the server default does not override the user's choice
        w.server_standard_setzen(true).unwrap();
        assert!(w.tor_aktiv().is_none());
    }

    #[test]
    fn server_flag_schaltet_laufende_sitzung_nicht_ab() {
        let d = tempfile::tempdir().unwrap();
        let w = wahl(d.path());
        assert!(w.tor_aktiv().is_some());
        w.server_standard_setzen(false).unwrap();
        // this run stays on Tor; the flag is stored for the next start
        assert!(w.tor_aktiv().is_some());
        assert_eq!(w.netzwahl().server_standard, Some(false));
        assert!(wahl(d.path()).tor_aktiv().is_none());
    }
}
