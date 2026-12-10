//! Tor API of the client (BA-20, D-34, T-18): status and start/retry. Tor is always on; there
//! is no switch and no direct connection to the real server.

use crate::fehler::Ergebnis;
use crate::{Klient, netz};

#[uniffi::export(async_runtime = "tokio")]
impl Klient {
    /// State of the built-in Tor client (`Aus` only for a local test server); changes also
    /// arrive via `Beobachter::tor_geaendert`.
    pub fn tor_status(&self) -> netz::TorStatus {
        self.tor
            .get()
            .map_or_else(netz::TorStatus::aus, |t| t.status())
    }

    /// Starts Tor now (app start) instead of on the first request; after `Fehler` or
    /// `Blockiert` („Erneut versuchen“) a new bootstrap attempt. The bootstrap runs on in the
    /// background; progress arrives via `Beobachter::tor_geaendert`.
    pub async fn tor_starten(&self) -> Ergebnis<()> {
        if let Some(t) = self.tor.get() {
            t.erneut_versuchen().await?;
        }
        Ok(())
    }
}
