//! Tor API of the client (BA-20, T-18): status, start and the per-device Tor setting.

use crate::fehler::{Ergebnis, KlientFehler};
use crate::{Klient, netz};

#[uniffi::export(async_runtime = "tokio")]
impl Klient {
    /// State of the built-in Tor client (`Aus` when requests go direct); changes also arrive
    /// via `Beobachter::tor_geaendert`.
    pub fn tor_status(&self) -> netz::TorStatus {
        self.wahl
            .get()
            .and_then(|w| w.tor_aktiv())
            .map_or_else(netz::TorStatus::aus, |t| t.status())
    }

    /// Starts Tor now (app start) instead of on the first request (bootstrap runs on).
    pub async fn tor_starten(&self) -> Ergebnis<()> {
        if let Some(t) = self.wahl.get().and_then(|w| w.tor_aktiv()) {
            t.starten().await?;
        }
        Ok(())
    }

    /// Setting „Über Tor verbinden“ (default on; `false` without an onion address).
    pub fn tor_einstellung(&self) -> bool {
        self.wahl
            .get()
            .is_some_and(|w| w.tor().is_some() && w.netzwahl().tor_an())
    }

    /// Changes „Über Tor verbinden“ (stored per device). The relay reconnects over the new
    /// path; nothing goes direct until the user switched Tor off here.
    pub async fn tor_einstellen(&self, an: bool) -> Ergebnis<()> {
        let w = self
            .wahl
            .get()
            .ok_or_else(|| KlientFehler::intern("wahl"))?;
        if an && w.tor().is_none() {
            return Err(KlientFehler::eingabe(
                "Tor ist in dieser App nicht verfügbar.",
            ));
        }
        w.tor_einstellen(an)?;
        self.relais.trennen().await;
        if let Some(t) = &self.beobachter {
            t.tor_geaendert(self.tor_status());
        }
        Ok(())
    }

    /// After a Tor failure the user confirmed „Ohne Tor verbinden“: direct connection until the
    /// app restarts or Tor is switched on again. Only call after an explicit confirmation
    /// (D-26: never a silent fallback).
    pub async fn ohne_tor_verbinden(&self) {
        if let Some(w) = self.wahl.get() {
            w.ohne_tor_bestaetigt();
            self.relais.trennen().await;
            if let Some(t) = &self.beobachter {
                t.tor_geaendert(self.tor_status());
            }
        }
    }
}
