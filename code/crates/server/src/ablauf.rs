//! Expiry (R-09, D-06) and the injectable clock.
//!
//! Hourly task: deletes items, blobs and replaced group tokens whose day is at least
//! `CHAT_AUFBEWAHRUNG_TAGE` (4) days back – with day granularity an item therefore lives at most
//! 4 days –, stale reader cursors, expired invites, contact codes and sessions, key packages
//! older than 60 days, group mailboxes without items and without deposit/fetch for 60 days,
//! and in-memory rate-limit windows and challenges.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use rusqlite::params;

use crate::{Fehler, Zustand, dateien, ordnung};

/// Key packages (incl. last-resort) are dropped after this many days; the device re-uploads
/// when the „wenige Schlüsselpakete“ flag shows up.
pub const SCHLUESSELPAKET_TAGE: i64 = 60;

/// Counts of one cleanup run.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Bericht {
    pub nachrichten: usize,
    pub dateien: usize,
    pub codes: usize,
    pub sitzungen: usize,
    pub schluesselpakete: usize,
    /// Idle empty group mailboxes (PB-08).
    pub gruppen: usize,
}

/// One cleanup run.
pub async fn aufraeumen(z: &Zustand) -> Result<Bericht, Fehler> {
    let jetzt = z.jetzt();
    let heute = z.heute();
    let grenze = heute - z.konfig.aufbewahrung_tage as i64;
    let mut b = Bericht::default();
    let alte_dateien: Vec<Vec<u8>> = {
        let mut conn = z.db();
        let tx = conn.transaction()?;
        b.nachrichten = tx.execute("DELETE FROM nachrichten WHERE tag <= ?1", [grenze])?;
        tx.execute("DELETE FROM lesemarken WHERE tag <= ?1", [grenze])?;
        b.gruppen = ordnung::ruhende_loeschen(&tx, heute - ordnung::RUHE_TAGE)?;
        tx.execute(
            "DELETE FROM push_wecker WHERE tag <= ?1",
            [heute - crate::push::WECKER_TAGE],
        )?;
        tx.execute(
            "DELETE FROM gruppen_token WHERE abgeloest_tag <= ?1",
            [grenze],
        )?;
        let ids = tx
            .prepare("DELETE FROM dateien WHERE tag <= ?1 RETURNING id")?
            .query_map([grenze], |r| r.get(0))?
            .collect::<Result<Vec<Vec<u8>>, _>>()?;
        b.codes = tx.execute("DELETE FROM einladungen WHERE ablauf_tag < ?1", [heute])?
            + tx.execute("DELETE FROM kontaktcodes WHERE ablauf_tag < ?1", [heute])?;
        tx.execute(
            "DELETE FROM einladungen_erstellt WHERE tag <= ?1",
            [heute - crate::einladungen::EINLADUNGEN_FENSTER_TAGE],
        )?;
        b.sitzungen = tx.execute("DELETE FROM sitzungen WHERE ablauf_tag < ?1", [heute])?;
        tx.execute("DELETE FROM loeschauftraege WHERE ablauf_tag < ?1", [heute])?;
        b.schluesselpakete = tx.execute(
            "DELETE FROM schluesselpakete WHERE tag <= ?1",
            params![heute - SCHLUESSELPAKET_TAGE],
        )?;
        tx.commit()?;
        // PB-10: copy the WAL into the database and truncate it (old page images included).
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        ids
    };
    for id in &alte_dateien {
        match tokio::fs::remove_file(dateien::pfad(z, id)).await {
            Ok(()) => b.dateien += 1,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    b.dateien += verwaiste_dateien(z).await?;
    z.begrenzer.aufraeumen(jetzt);
    z.herausforderungen.aufraeumen(jetzt);
    Ok(b)
}

/// Removes files without a database row (aborted uploads, crashes) older than one hour.
async fn verwaiste_dateien(z: &Zustand) -> Result<usize, Fehler> {
    let mut geloescht = 0;
    let mut eintraege = tokio::fs::read_dir(z.konfig.dateien()).await?;
    while let Some(e) = eintraege.next_entry().await? {
        let alt = e
            .metadata()
            .await?
            .modified()
            .ok()
            .and_then(|m| m.elapsed().ok())
            .is_some_and(|d| d > Duration::from_secs(3600));
        if !alt {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        let bekannt = !name.starts_with('.')
            && z.db().query_row(
                "SELECT EXISTS(SELECT 1 FROM dateien WHERE lower(hex(id)) = ?1)",
                [&name],
                |r| r.get::<_, bool>(0),
            )?;
        if !bekannt {
            tokio::fs::remove_file(e.path()).await?;
            geloescht += 1;
        }
    }
    Ok(geloescht)
}

/// Starts the hourly cleanup (first run right away).
pub fn starten(z: Zustand) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut takt = tokio::time::interval(Duration::from_secs(3600));
        loop {
            takt.tick().await;
            match aufraeumen(&z).await {
                Ok(b) => tracing::info!(
                    nachrichten = b.nachrichten,
                    dateien = b.dateien,
                    codes = b.codes,
                    sitzungen = b.sitzungen,
                    schluesselpakete = b.schluesselpakete,
                    gruppen = b.gruppen,
                    "cleanup"
                ),
                Err(e) => tracing::error!("cleanup failed: {e:?}"),
            }
        }
    })
}

/// Source of the current unix time in seconds.
pub trait Uhr: Send + Sync {
    fn jetzt(&self) -> u64;
}

/// Real system clock.
pub struct SystemUhr;

impl Uhr for SystemUhr {
    fn jetzt(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }
}

/// Settable clock for tests.
pub struct TestUhr(AtomicU64);

impl TestUhr {
    pub fn neu(sekunden: u64) -> Self {
        Self(AtomicU64::new(sekunden))
    }

    pub fn vorstellen(&self, sekunden: u64) {
        self.0.fetch_add(sekunden, Ordering::SeqCst);
    }
}

impl Uhr for TestUhr {
    fn jetzt(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}
