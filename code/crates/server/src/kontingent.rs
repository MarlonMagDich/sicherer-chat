//! Disk quotas (PB-06): per-account daily byte budgets for deposits and blobs, and a global
//! free-space guard that refuses new data while the data directory's file system is low.
//! Counters live in the rate limiter (memory only, day windows in UTC).

use crate::sitzung::Sitzung;
use crate::{Fehler, Zustand, db};

/// Refuses new data unless the data directory keeps `CHAT_MIN_FREI_MB` free.
pub fn platz_pruefen(z: &Zustand) -> Result<(), Fehler> {
    if z.konfig.min_frei == 0 {
        return Ok(());
    }
    let frei = rustix::fs::statvfs(&z.konfig.daten)
        .map(|s| s.f_bavail.saturating_mul(s.f_frsize))
        .map_err(|e| {
            tracing::error!("statvfs: {e}");
            Fehler::Intern
        })?;
    if frei < z.konfig.min_frei {
        tracing::warn!("disk space low, refusing new data");
        return Err(Fehler::Grenze("speicher_voll"));
    }
    Ok(())
}

/// Counts `bytes` deposited by the account today; `zu_viele_anfragen` beyond the quota.
pub fn einwurf(z: &Zustand, s: &Sitzung, bytes: usize) -> Result<(), Fehler> {
    z.begrenzer.menge(
        s.konto_schluessel("einwurf_bytes"),
        bytes as u64,
        (z.konfig.quote_einwurf, db::TAG),
        z.jetzt(),
    )
}

/// Counts `bytes` of blobs uploaded by the account today; `zu_viele_anfragen` beyond the quota.
pub fn datei(z: &Zustand, s: &Sitzung, bytes: u64) -> Result<(), Fehler> {
    z.begrenzer.menge(
        s.konto_schluessel("datei_bytes"),
        bytes,
        (z.konfig.quote_dateien, db::TAG),
        z.jetzt(),
    )
}
