//! SQLite schema and migrations. The database holds no plaintext, no IP addresses and no exact
//! timestamps: every time column is a day number (`unix seconds / 86400`, UTC). Secrets that
//! grant access (session tokens, mailbox tokens, invite codes, file capabilities) are stored only
//! as SHA-256 hashes.

use std::path::Path;
use std::time::Duration;

use rusqlite::Connection;

/// Seconds per day; all stored times are `secs / TAG`.
pub const TAG: u64 = 86_400;

/// How long a query waits for a lock another process holds on the database file.
const SPERRE_WARTEN: Duration = Duration::from_secs(5);

/// Day number of a unix time in seconds.
pub fn tag(sekunden: u64) -> i64 {
    (sekunden / TAG) as i64
}

/// Mailbox kinds in `nachrichten` / `lesemarken` (separate key spaces, so a client-chosen group
/// id can never alias a device inbox or an account's request mailbox).
pub mod art {
    pub const GRUPPE: i64 = 1;
    pub const GERAET: i64 = 2;
    pub const ANFRAGE: i64 = 3;
}

/// Migrations in order; `PRAGMA user_version` counts the applied ones.
const MIGRATIONEN: &[&str] = &[
    r#"
CREATE TABLE einstellungen (
    schluessel TEXT PRIMARY KEY,
    wert TEXT NOT NULL
) STRICT;

CREATE TABLE konten (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    tag INTEGER NOT NULL
) STRICT;

-- Device credential: Ed25519 + ML-DSA-65 public keys (login) and the opaque MLS credential.
CREATE TABLE geraete (
    id INTEGER PRIMARY KEY,
    konto INTEGER NOT NULL REFERENCES konten(id) ON DELETE CASCADE,
    ed25519 BLOB NOT NULL UNIQUE,
    mldsa BLOB NOT NULL,
    credential BLOB NOT NULL,
    tag INTEGER NOT NULL
) STRICT;
CREATE INDEX geraete_konto ON geraete(konto);

CREATE TABLE sitzungen (
    token_hash BLOB PRIMARY KEY,
    geraet INTEGER NOT NULL REFERENCES geraete(id) ON DELETE CASCADE,
    ablauf_tag INTEGER NOT NULL
) STRICT;

CREATE TABLE schluesselpakete (
    id INTEGER PRIMARY KEY,
    geraet INTEGER NOT NULL REFERENCES geraete(id) ON DELETE CASCADE,
    paket BLOB NOT NULL,
    letzte_reserve INTEGER NOT NULL DEFAULT 0 CHECK (letzte_reserve IN (0, 1)),
    tag INTEGER NOT NULL
) STRICT;
CREATE INDEX schluesselpakete_geraet ON schluesselpakete(geraet, letzte_reserve, id);
CREATE UNIQUE INDEX schluesselpakete_reserve ON schluesselpakete(geraet) WHERE letzte_reserve = 1;

-- Registration invites; konto NULL = created by the operator CLI.
CREATE TABLE einladungen (
    hash BLOB PRIMARY KEY,
    konto INTEGER REFERENCES konten(id) ON DELETE CASCADE,
    ablauf_tag INTEGER NOT NULL
) STRICT;
CREATE INDEX einladungen_konto ON einladungen(konto);

CREATE TABLE kontaktcodes (
    hash BLOB PRIMARY KEY,
    konto INTEGER NOT NULL REFERENCES konten(id) ON DELETE CASCADE,
    ablauf_tag INTEGER NOT NULL
) STRICT;

-- Device inbox: addressed by SHA-256 of the inbox token (published in the directory);
-- fetching needs the token itself and the owning device's session.
CREATE TABLE geraete_postfaecher (
    token_hash BLOB PRIMARY KEY,
    geraet INTEGER NOT NULL UNIQUE REFERENCES geraete(id) ON DELETE CASCADE,
    naechste_seq INTEGER NOT NULL DEFAULT 1
) STRICT;

-- Contact-request mailbox, one per account.
CREATE TABLE anfrage_postfaecher (
    konto INTEGER PRIMARY KEY REFERENCES konten(id) ON DELETE CASCADE,
    naechste_seq INTEGER NOT NULL DEFAULT 1
) STRICT;

-- Group mailbox: random id, current MLS epoch (commit ordering), next sequence number.
CREATE TABLE gruppen_postfaecher (
    id BLOB PRIMARY KEY,
    epoche INTEGER NOT NULL,
    naechste_seq INTEGER NOT NULL DEFAULT 1,
    tag INTEGER NOT NULL
) STRICT;

-- Delivery tokens of a group mailbox (hashes). A commit may rotate the token; replaced tokens
-- stay valid for the retention period so devices that missed several epochs can catch up.
CREATE TABLE gruppen_token (
    token_hash BLOB PRIMARY KEY,
    postfach BLOB NOT NULL REFERENCES gruppen_postfaecher(id) ON DELETE CASCADE,
    abgeloest_tag INTEGER
) STRICT;
CREATE INDEX gruppen_token_postfach ON gruppen_token(postfach);

-- Opaque padded ciphertext; no sender. erwartet = devices that must acknowledge.
CREATE TABLE nachrichten (
    art INTEGER NOT NULL,
    postfach BLOB NOT NULL,
    seq INTEGER NOT NULL,
    epoche INTEGER,
    ist_commit INTEGER NOT NULL DEFAULT 0,
    daten BLOB NOT NULL,
    erwartet INTEGER NOT NULL,
    tag INTEGER NOT NULL,
    PRIMARY KEY (art, postfach, seq)
) STRICT;
CREATE INDEX nachrichten_tag ON nachrichten(tag);

-- Per-reader cursor (last acknowledged seq); reader = device id or an anonymous group reader id.
CREATE TABLE lesemarken (
    art INTEGER NOT NULL,
    postfach BLOB NOT NULL,
    leser BLOB NOT NULL,
    bis INTEGER NOT NULL,
    tag INTEGER NOT NULL,
    PRIMARY KEY (art, postfach, leser)
) STRICT;

-- Blobs: id = SHA-256 of the capability; content lives in <daten>/dateien/<hex id>.
CREATE TABLE dateien (
    id BLOB PRIMARY KEY,
    groesse INTEGER NOT NULL,
    erwartet INTEGER NOT NULL,
    tag INTEGER NOT NULL
) STRICT;
CREATE INDEX dateien_tag ON dateien(tag);

CREATE TABLE datei_abrufe (
    datei BLOB NOT NULL REFERENCES dateien(id) ON DELETE CASCADE,
    leser BLOB NOT NULL,
    PRIMARY KEY (datei, leser)
) STRICT;
"#,
    r#"
-- BA-08: epoch window of a delivery token. A token reads and acknowledges only items of the
-- epochs it was current in (von..bis; bis = NULL while current): members added later do not see
-- or count older items, removed members see nothing after their last epoch.
ALTER TABLE gruppen_token ADD COLUMN von_epoche INTEGER NOT NULL DEFAULT 0;
ALTER TABLE gruppen_token ADD COLUMN bis_epoche INTEGER;
ALTER TABLE lesemarken ADD COLUMN von_epoche INTEGER NOT NULL DEFAULT 0;
ALTER TABLE lesemarken ADD COLUMN bis_epoche INTEGER;
"#,
    r#"
-- BA-09: push subscription per device and wake-up registrations (which mailbox wakes which
-- device; only for devices with push on, from their own fetches, dropped after 30 days unused).
CREATE TABLE push_abos (
    geraet INTEGER PRIMARY KEY REFERENCES geraete(id) ON DELETE CASCADE,
    art TEXT NOT NULL,
    ziel TEXT NOT NULL,
    tag INTEGER NOT NULL
);
CREATE TABLE push_wecker (
    art INTEGER NOT NULL,
    schluessel BLOB NOT NULL,
    geraet INTEGER NOT NULL REFERENCES push_abos(geraet) ON DELETE CASCADE,
    tag INTEGER NOT NULL,
    PRIMARY KEY (art, schluessel, geraet)
) WITHOUT ROWID;
CREATE INDEX push_wecker_geraet ON push_wecker(geraet);
"#,
    r#"
-- BA-13 PB-09: account and device ids are never reused (AUTOINCREMENT), so mailboxes and
-- rate-limit keys derived from them cannot pass to a later account. Rebuilt with their data;
-- runs with foreign keys off (see `migrieren`), references by name stay valid.
-- gruppen_postfaecher.tag is from now on the last day with a deposit or fetch (PB-08).
CREATE TABLE konten_neu (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    tag INTEGER NOT NULL
) STRICT;
INSERT INTO konten_neu (id, name, tag) SELECT id, name, tag FROM konten;
DROP TABLE konten;
ALTER TABLE konten_neu RENAME TO konten;

CREATE TABLE geraete_neu (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    konto INTEGER NOT NULL REFERENCES konten(id) ON DELETE CASCADE,
    ed25519 BLOB NOT NULL UNIQUE,
    mldsa BLOB NOT NULL,
    credential BLOB NOT NULL,
    tag INTEGER NOT NULL
) STRICT;
INSERT INTO geraete_neu (id, konto, ed25519, mldsa, credential, tag)
    SELECT id, konto, ed25519, mldsa, credential, tag FROM geraete;
DROP TABLE geraete;
ALTER TABLE geraete_neu RENAME TO geraete;
CREATE INDEX geraete_konto ON geraete(konto);
"#,
    // PB2-03: invites created per account, also after they were consumed (day only, kept
    // EINLADUNGEN_FENSTER_TAGE days).
    r#"
CREATE TABLE einladungen_erstellt (
    konto INTEGER NOT NULL REFERENCES konten(id) ON DELETE CASCADE,
    tag INTEGER NOT NULL
) STRICT;
CREATE INDEX einladungen_erstellt_konto ON einladungen_erstellt(konto, tag);
"#,
    // BA-14 T06: sealed reports (no account link, day only).
    r#"
CREATE TABLE meldungen (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    daten BLOB NOT NULL,
    tag INTEGER NOT NULL
) STRICT;
"#,
    // BA-21 T03: attestation level of a device (`app`/`warnung`; NULL = added while
    // attestation was off). Nothing else of the attestation is kept.
    r#"
ALTER TABLE geraete ADD COLUMN stufe TEXT;
ALTER TABLE geraete ADD COLUMN bestaetigung BLOB;
-- T06: wipe command for a removed device, handed out when it tries to log in (keyed by its
-- device key; opaque, account-signed; kept LOESCHAUFTRAG_TAGE days, or until the account is
-- deleted).
CREATE TABLE loeschauftraege (
    ed25519 BLOB PRIMARY KEY,
    konto INTEGER NOT NULL REFERENCES konten(id) ON DELETE CASCADE,
    mldsa BLOB NOT NULL,
    befehl BLOB NOT NULL,
    ablauf_tag INTEGER NOT NULL
) STRICT;
"#,
    // BA-23 T07 (D-30): operator invite for the App Review test contact – the device registered
    // with it needs no attestation and always gets the level „Gerät mit Warnung“.
    r#"
ALTER TABLE einladungen ADD COLUMN ohne_attestierung INTEGER NOT NULL DEFAULT 0;
"#,
    // BA-25 T09: reusable operator invite for store reviewers (Google Play rejects single-use
    // codes as review access) – remaining registrations; 1 = ordinary single-use invite.
    r#"
ALTER TABLE einladungen ADD COLUMN nutzungen INTEGER NOT NULL DEFAULT 1;
"#,
    // BA-30 (R-33): the device's notification sound for APNs alerts (standard | eigen | aus).
    r#"
ALTER TABLE push_abos ADD COLUMN ton TEXT NOT NULL DEFAULT 'standard';
-- BA-30 (AU-30): the device muted this chat – no wake-up (flag sent with every fetch).
ALTER TABLE push_wecker ADD COLUMN stumm INTEGER NOT NULL DEFAULT 0;
"#,
];

/// Opens (or creates) the database and applies pending migrations.
pub fn oeffnen(pfad: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(pfad)?;
    einrichten(&conn)?;
    Ok(conn)
}

/// In-memory database for tests.
pub fn im_speicher() -> rusqlite::Result<Connection> {
    let conn = Connection::open_in_memory()?;
    einrichten(&conn)?;
    Ok(conn)
}

fn einrichten(conn: &Connection) -> rusqlite::Result<()> {
    // secure_delete overwrites deleted rows, so fetched ciphertext does not linger in free pages.
    // journal_size_limit = 0 truncates the WAL after each checkpoint that resets it (PB-10);
    // the hourly cleanup forces one, so deleted ciphertext does not linger in `chat.db-wal`.
    conn.execute_batch(
        "PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA secure_delete = ON;
         PRAGMA journal_size_limit = 0;",
    )?;
    conn.busy_timeout(SPERRE_WARTEN)?;
    migrieren(conn)
}

fn migrieren(conn: &Connection) -> rusqlite::Result<()> {
    migrieren_bis(conn, MIGRATIONEN.len())
}

/// Applies pending migrations up to number `bis` (tests build older schema versions with it).
/// Foreign keys are off meanwhile (table rebuilds would otherwise cascade-delete); each step
/// must leave no violation behind, checked before its commit.
#[doc(hidden)]
pub fn migrieren_bis(conn: &Connection, bis: usize) -> rusqlite::Result<()> {
    let stand: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if stand as usize >= bis {
        return Ok(());
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF")?;
    let ergebnis = (|| {
        for (i, sql) in MIGRATIONEN
            .iter()
            .enumerate()
            .take(bis)
            .skip(stand as usize)
        {
            let tx = conn.unchecked_transaction()?;
            tx.execute_batch(sql)?;
            if tx.prepare("PRAGMA foreign_key_check")?.exists([])? {
                return Err(rusqlite::Error::SqliteFailure(
                    rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY),
                    Some(format!("migration {} breaks foreign keys", i + 1)),
                ));
            }
            tx.pragma_update(None, "user_version", i as i64 + 1)?;
            tx.commit()?;
        }
        Ok(())
    })();
    conn.execute_batch("PRAGMA foreign_keys = ON")?;
    ergebnis
}

/// Reads from the database file (health check, D-45). A bare `SELECT 1` would never touch the
/// file; an empty table is fine. Never waits for a file lock: `false` if another process holds it.
pub fn lesbar(conn: &Connection) -> rusqlite::Result<bool> {
    conn.busy_timeout(Duration::ZERO)?;
    let ergebnis = conn.query_row("SELECT EXISTS(SELECT 1 FROM einstellungen)", [], |_| Ok(()));
    conn.busy_timeout(SPERRE_WARTEN)?;
    match ergebnis {
        Err(e) if e.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy) => Ok(false),
        sonst => sonst.map(|()| true),
    }
}

/// Reads a setting from `einstellungen`.
pub fn einstellung(conn: &Connection, schluessel: &str) -> rusqlite::Result<Option<String>> {
    use rusqlite::OptionalExtension;
    conn.query_row(
        "SELECT wert FROM einstellungen WHERE schluessel = ?1",
        [schluessel],
        |r| r.get(0),
    )
    .optional()
}

/// Writes a setting to `einstellungen`.
pub fn einstellung_setzen(conn: &Connection, schluessel: &str, wert: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO einstellungen (schluessel, wert) VALUES (?1, ?2)
         ON CONFLICT(schluessel) DO UPDATE SET wert = excluded.wert",
        [schluessel, wert],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Schema check: no column may hold IPs, exact times or plaintext-ish names.
    #[test]
    fn schema_ohne_ip_und_zeitstempel() {
        let conn = im_speicher().unwrap();
        let mut abfrage = conn
            .prepare(
                "SELECT m.name, p.name, p.type FROM sqlite_master m, pragma_table_info(m.name) p
                 WHERE m.type = 'table'",
            )
            .unwrap();
        let spalten: Vec<(String, String, String)> = abfrage
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(spalten.len() > 40);
        for (tabelle, spalte, typ) in &spalten {
            let s = spalte.to_lowercase();
            for verboten in [
                "ip", "adresse", "zeit", "time", "absender", "sender", "klartext",
            ] {
                assert!(!s.contains(verboten), "{tabelle}.{spalte}");
            }
            if s.contains("tag") {
                assert_eq!(typ, "INTEGER", "{tabelle}.{spalte} must be a day number");
            }
        }
    }

    #[test]
    fn migration_idempotent() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("t.db");
        drop(oeffnen(&p).unwrap());
        let conn = oeffnen(&p).unwrap();
        let v: i64 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(v as usize, MIGRATIONEN.len());
        einstellung_setzen(&conn, "a", "1").unwrap();
        einstellung_setzen(&conn, "a", "2").unwrap();
        assert_eq!(einstellung(&conn, "a").unwrap().as_deref(), Some("2"));
    }

    #[test]
    fn tag_rundet() {
        assert_eq!(tag(TAG * 3 + 86_399), 3);
    }
}
