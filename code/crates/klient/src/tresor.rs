//! Encrypted local store („Tresor“, port of `web/src/lib/speicher.ts`): one SQLCipher database
//! under a random 256-bit store key. The key itself is never stored; `entsperren.rs` keeps it
//! wrapped per unlock factor in a separate file.
//!
//! Schema (user_version 1): `daten(name TEXT PRIMARY KEY, wert BLOB)` – named records like the
//! web store (`kern` = crypto state export, `konto` = account data, `kontakt:<gruppe>`, …). The
//! whole file is encrypted (pages, names, indexes), so names need no extra HMAC (PC-13 in the web
//! client). Journal mode DELETE: no `-wal` file is ever created or read (RUSTSEC-2026-0502).

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Serialize, de::DeserializeOwned};
use zeroize::{Zeroize, Zeroizing};

use crate::fehler::{Ergebnis, KlientFehler};

/// File name of the encrypted store inside the app's data directory.
pub const DATEI: &str = "tresor.db";
const SCHEMA: i32 = 1;

/// Random 256-bit store key; wiped on drop.
#[derive(Clone)]
pub struct Speicherschluessel(Zeroizing<[u8; 32]>);

impl Speicherschluessel {
    /// Fresh random key for a new store.
    pub fn neu() -> Ergebnis<Self> {
        let mut k = Zeroizing::new([0u8; 32]);
        getrandom::fill(k.as_mut()).map_err(|_| KlientFehler::intern("zufall"))?;
        Ok(Self(k))
    }

    pub fn aus_bytes(bytes: &[u8]) -> Ergebnis<Self> {
        let mut k = Zeroizing::new([0u8; 32]);
        if bytes.len() != 32 {
            return Err(KlientFehler::intern("schluessellaenge"));
        }
        k.copy_from_slice(bytes);
        Ok(Self(k))
    }

    pub fn bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub(crate) fn bytes_mut(&mut self) -> &mut [u8; 32] {
        &mut self.0
    }

    /// SQLCipher raw key literal `x'<hex>'` (no PBKDF2: the key is already random).
    fn pragma(&self) -> Zeroizing<String> {
        let mut s = Zeroizing::new(String::with_capacity(67));
        s.push_str("x'");
        for b in self.0.iter() {
            s.push(char::from(b"0123456789ABCDEF"[usize::from(b >> 4)]));
            s.push(char::from(b"0123456789ABCDEF"[usize::from(b & 15)]));
        }
        s.push('\'');
        s
    }
}

impl std::fmt::Debug for Speicherschluessel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Speicherschluessel(…)")
    }
}

/// The opened store. Dropping it closes the database (SQLCipher wipes its key copy and, with
/// `cipher_memory_security`, freed pages).
pub struct Tresor {
    conn: Connection,
}

/// Path of the store in `verzeichnis`.
pub fn pfad(verzeichnis: &Path) -> PathBuf {
    verzeichnis.join(DATEI)
}

/// Whether a store file exists in `verzeichnis`.
pub fn vorhanden(verzeichnis: &Path) -> bool {
    pfad(verzeichnis).exists()
}

impl Tresor {
    /// Creates a new, empty store (an old one is deleted first).
    pub fn anlegen(verzeichnis: &Path, schluessel: &Speicherschluessel) -> Ergebnis<Self> {
        loeschen(verzeichnis)?;
        let t = Self::verbinden(&pfad(verzeichnis), schluessel)?;
        // Not WITHOUT ROWID (FE-07): there the values are part of the search tree, so finding one
        // name reads and decrypts large neighbouring records. Older stores keep their table; every
        // statement here works with both.
        t.conn.execute_batch(
            "CREATE TABLE daten (name TEXT PRIMARY KEY NOT NULL, wert BLOB NOT NULL);",
        )?;
        t.conn.pragma_update(None, "user_version", SCHEMA)?;
        Ok(t)
    }

    /// Opens an existing store; `Entsperren` error if the key does not fit.
    pub fn oeffnen(verzeichnis: &Path, schluessel: &Speicherschluessel) -> Ergebnis<Self> {
        let p = pfad(verzeichnis);
        if !p.exists() {
            return Err(KlientFehler::intern("kein tresor"));
        }
        let t = Self::verbinden(&p, schluessel)?;
        let version: i32 = t
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(|_| KlientFehler::entsperren("Der Speicher ließ sich nicht öffnen."))?;
        if version != SCHEMA {
            return Err(KlientFehler::intern("schema"));
        }
        Ok(t)
    }

    fn verbinden(p: &Path, schluessel: &Speicherschluessel) -> Ergebnis<Self> {
        let conn = Connection::open(p)?;
        conn.pragma_update(None, "key", schluessel.pragma().as_str())?;
        conn.pragma_update(None, "cipher_memory_security", "ON")?;
        // First read decides whether the key fits (wrong key → "file is not a database").
        conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
            r.get::<_, i64>(0)
        })
        .map_err(|_| KlientFehler::entsperren("Der Speicher ließ sich nicht öffnen."))?;
        conn.pragma_update(None, "journal_mode", "DELETE")?;
        conn.pragma_update(None, "secure_delete", "ON")?;
        conn.pragma_update(None, "temp_store", "MEMORY")?;
        Ok(Self { conn })
    }

    pub fn schreiben(&self, name: &str, daten: &[u8]) -> Ergebnis<()> {
        self.conn.execute(
            "INSERT INTO daten (name, wert) VALUES (?1, ?2) \
             ON CONFLICT (name) DO UPDATE SET wert = excluded.wert",
            params![name, daten],
        )?;
        Ok(())
    }

    pub fn lesen(&self, name: &str) -> Ergebnis<Option<Zeroizing<Vec<u8>>>> {
        Ok(self
            .conn
            .query_row("SELECT wert FROM daten WHERE name = ?1", [name], |r| {
                r.get::<_, Vec<u8>>(0)
            })
            .optional()?
            .map(Zeroizing::new))
    }

    pub fn entfernen(&self, name: &str) -> Ergebnis<()> {
        self.conn
            .execute("DELETE FROM daten WHERE name = ?1", [name])?;
        Ok(())
    }

    /// Names of all records starting with `praefix`, sorted.
    pub fn namen(&self, praefix: &str) -> Ergebnis<Vec<String>> {
        let mut s = self.conn.prepare(
            "SELECT name FROM daten WHERE substr(name, 1, length(?1)) = ?1 ORDER BY name",
        )?;
        let namen = s
            .query_map([praefix], |r| r.get(0))?
            .collect::<Result<Vec<String>, _>>()?;
        Ok(namen)
    }

    pub fn schreiben_json<T: Serialize>(&self, name: &str, wert: &T) -> Ergebnis<()> {
        let mut bytes = serde_json::to_vec(wert).map_err(|_| KlientFehler::intern("json"))?;
        let r = self.schreiben(name, &bytes);
        bytes.zeroize();
        r
    }

    pub fn lesen_json<T: DeserializeOwned>(&self, name: &str) -> Ergebnis<Option<T>> {
        match self.lesen(name)? {
            None => Ok(None),
            Some(b) => serde_json::from_slice(&b)
                .map(Some)
                .map_err(|_| KlientFehler::intern("json")),
        }
    }

    /// Several writes as one transaction (all or nothing).
    pub fn transaktion<R>(&mut self, f: impl FnOnce(&Tresor) -> Ergebnis<R>) -> Ergebnis<R> {
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        match f(self) {
            Ok(r) => {
                self.conn.execute_batch("COMMIT")?;
                Ok(r)
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }
}

/// Deletes the store file and its journal.
pub fn loeschen(verzeichnis: &Path) -> Ergebnis<()> {
    for endung in ["", "-journal", "-wal", "-shm"] {
        let p = verzeichnis.join(format!("{DATEI}{endung}"));
        match std::fs::remove_file(&p) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(KlientFehler::intern("loeschen")),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn datensaetze_und_falscher_schluessel() {
        let dir = tempfile::tempdir().unwrap();
        let k = Speicherschluessel::neu().unwrap();
        {
            let t = Tresor::anlegen(dir.path(), &k).unwrap();
            t.schreiben("kern", b"geheimer zustand").unwrap();
            t.schreiben_json("konto", &serde_json::json!({"name": "anna"}))
                .unwrap();
            t.schreiben("kontakt:b", b"2").unwrap();
            t.schreiben("kontakt:a", b"1").unwrap();
            t.schreiben("kontakt:a", b"1b").unwrap();
            assert_eq!(t.namen("kontakt:").unwrap(), ["kontakt:a", "kontakt:b"]);
            t.entfernen("kontakt:b").unwrap();
        }
        // Ciphertext on disk: neither names nor values readable.
        let roh = std::fs::read(pfad(dir.path())).unwrap();
        assert!(!roh.windows(16).any(|w| w == b"geheimer zustand"));
        assert!(!roh.windows(9).any(|w| w == b"kontakt:a"));
        assert!(!roh.starts_with(b"SQLite format 3"));

        let t = Tresor::oeffnen(dir.path(), &k).unwrap();
        assert_eq!(
            t.lesen("kern").unwrap().unwrap().as_slice(),
            b"geheimer zustand"
        );
        assert_eq!(t.lesen("kontakt:a").unwrap().unwrap().as_slice(), b"1b");
        assert!(t.lesen("kontakt:b").unwrap().is_none());
        let v: serde_json::Value = t.lesen_json("konto").unwrap().unwrap();
        assert_eq!(v["name"], "anna");
        drop(t);

        let falsch = Speicherschluessel::neu().unwrap();
        assert!(matches!(
            Tresor::oeffnen(dir.path(), &falsch),
            Err(KlientFehler::Entsperren { .. })
        ));
        loeschen(dir.path()).unwrap();
        assert!(!vorhanden(dir.path()));
    }

    /// Stores created before FE-07 keep their `WITHOUT ROWID` table and stay fully usable.
    #[test]
    fn alte_tabelle_bleibt_nutzbar() {
        let dir = tempfile::tempdir().unwrap();
        let k = Speicherschluessel::neu().unwrap();
        {
            let t = Tresor::verbinden(&pfad(dir.path()), &k).unwrap();
            t.conn
                .execute_batch(
                    "CREATE TABLE daten (name TEXT PRIMARY KEY NOT NULL, wert BLOB NOT NULL) WITHOUT ROWID;",
                )
                .unwrap();
            t.conn.pragma_update(None, "user_version", SCHEMA).unwrap();
            t.schreiben("kontakt:b", &[7; 20_000]).unwrap();
        }
        let mut t = Tresor::oeffnen(dir.path(), &k).unwrap();
        t.transaktion(|t| t.schreiben("kontakt:a", b"1")).unwrap();
        t.schreiben("kontakt:a", b"2").unwrap();
        assert_eq!(t.namen("kontakt:").unwrap(), ["kontakt:a", "kontakt:b"]);
        assert_eq!(t.lesen("kontakt:a").unwrap().unwrap().as_slice(), b"2");
        assert_eq!(
            t.lesen("kontakt:b").unwrap().unwrap().as_slice(),
            [7; 20_000]
        );
        t.entfernen("kontakt:b").unwrap();
        assert!(t.lesen("kontakt:b").unwrap().is_none());
    }

    #[test]
    fn transaktion_ist_atomar() {
        let dir = tempfile::tempdir().unwrap();
        let k = Speicherschluessel::neu().unwrap();
        let mut t = Tresor::anlegen(dir.path(), &k).unwrap();
        let r: Ergebnis<()> = t.transaktion(|t| {
            t.schreiben("a", b"1")?;
            Err(KlientFehler::intern("abbruch"))
        });
        assert!(r.is_err());
        assert!(t.lesen("a").unwrap().is_none());
        t.transaktion(|t| t.schreiben("a", b"1")).unwrap();
        assert!(t.lesen("a").unwrap().is_some());
    }
}
