//! Registration invites and contact invite codes.
//!
//! - `POST /api/einladungen` creates a one-time registration invite (7 days); each account may
//!   hold `CHAT_EINLADUNGEN_PRO_KONTO` open invites at a time. `GET` shows the count.
//! - `POST /api/kontaktcodes` creates a contact invite code valid 24 hours (single use).
//! - `POST /api/kontaktcodes/einloesen` turns a code into the inviter's username, after which
//!   the client fetches key packages and deposits a contact request into the inviter's
//!   contact-request mailbox (`anfrage_postfaecher`, one per account, see `relais.rs`).
//!
//! Code format: 20 bytes = expiry hour (u32, big endian, hours since the unix epoch) + 16
//! random bytes (128 bits, PB-12), written as 32 Crockford base32 characters in groups of four
//! (older 15-byte / 24-character codes are still accepted until they expire). The database keeps
//! only SHA-256 of the bytes and the expiry *day*; the exact expiry hour travels inside the
//! code (bound by the hash), so validity is precise without exact timestamps in the database.

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{delete, post};
use axum::{Json, Router};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

use crate::begrenzung::grenze;
use crate::konto::Sitzung;
use crate::{Eingabe, Fehler, Pfad, Zustand, aus_b64_fest, b64, db, hash, zufall};

const ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
/// Expiry hour (4 bytes) + 16 random bytes (128 bits, PB-12) = 32 characters.
const LAENGE: usize = 20;
/// Codes issued before BA-13 T08 (11 random bytes, 24 characters) stay valid until they expire.
const LAENGE_ALT: usize = 15;

/// Registration invites are valid 7 days.
pub const EINLADUNG_STUNDEN: u64 = 7 * 24;
/// Contact invite codes are valid 24 hours (R-03).
pub const KONTAKTCODE_STUNDEN: u64 = 24;

/// Max open contact codes per account.
pub const MAX_KONTAKTCODES: i64 = 20;
/// Window for the cap on created invites (2 × `einladungen_pro_konto` per window; PB2-03).
pub const EINLADUNGEN_FENSTER_TAGE: i64 = 30;

pub fn routen() -> Router<Zustand> {
    Router::new()
        .route(
            "/api/einladungen",
            post(einladung_erstellen).get(einladungen_zaehlen),
        )
        .route("/api/einladungen/{code}", delete(einladung_zurueckziehen))
        .route("/api/kontaktcodes", post(kontaktcode_erstellen))
        .route("/api/kontaktcodes/einloesen", post(kontaktcode_einloesen))
}

fn offene_einladungen(conn: &Connection, konto: i64, heute: i64) -> Result<i64, Fehler> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM einladungen WHERE konto = ?1 AND ablauf_tag >= ?2",
        params![konto, heute],
        |r| r.get(0),
    )?)
}

/// Open invites of the caller (BA-16 T09): count, limit and per invite its id (base64url of the
/// stored hash – the server never knows the code) and expiry day. Soonest expiry first.
async fn einladungen_zaehlen(State(z): State<Zustand>, s: Sitzung) -> Result<Json<Value>, Fehler> {
    let conn = z.db();
    let mut abfrage = conn.prepare(
        "SELECT hash, ablauf_tag FROM einladungen WHERE konto = ?1 AND ablauf_tag >= ?2
         ORDER BY ablauf_tag, hash",
    )?;
    let einladungen = abfrage
        .query_map(params![s.konto, z.heute()], |r| {
            let h: Vec<u8> = r.get(0)?;
            let tag: i64 = r.get(1)?;
            Ok(json!({ "id": b64(&h), "ablauf_tag": tag }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(json!({
        "offen": einladungen.len(),
        "max": z.konfig.einladungen_pro_konto,
        "einladungen": einladungen,
    })))
}

/// Hash for a path segment: an invite code (as shared) or the id from the list.
fn einladung_hash(text: &str, jetzt: u64) -> Result<[u8; 32], Fehler> {
    if text.len() == 43
        && let Ok(h) = aus_b64_fest::<32>(text)
    {
        return Ok(h);
    }
    pruefen(text, jetzt).ok_or(Fehler::NichtGefunden)
}

/// Revokes an open invite (BA-16 T09, AE-02). Only the creator, only while unused – a used
/// invite is already gone. Unknown, foreign and used invites all answer 404 (no oracle). The
/// creation counter (`einladungen_erstellt`) stays, so revoking does not raise the monthly cap.
async fn einladung_zurueckziehen(
    State(z): State<Zustand>,
    s: Sitzung,
    Pfad(code): Pfad<String>,
) -> Result<StatusCode, Fehler> {
    let h = einladung_hash(&code, z.jetzt())?;
    let geloescht = z.db().execute(
        "DELETE FROM einladungen WHERE hash = ?1 AND konto = ?2 AND ablauf_tag >= ?3",
        params![h, s.konto, z.heute()],
    )?;
    if geloescht == 1 {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Fehler::NichtGefunden)
    }
}

async fn einladung_erstellen(
    State(z): State<Zustand>,
    s: Sitzung,
) -> Result<(StatusCode, Json<Value>), Fehler> {
    let conn = z.db();
    let heute = z.heute();
    let offen = offene_einladungen(&conn, s.konto, heute)?;
    if offen >= z.konfig.einladungen_pro_konto as i64 {
        return Err(Fehler::Grenze("einladungen_aufgebraucht"));
    }
    // PB2-03: consumed invites count too, so one account cannot mint unlimited accounts.
    let erstellt: i64 = conn.query_row(
        "SELECT COUNT(*) FROM einladungen_erstellt WHERE konto = ?1 AND tag > ?2",
        params![s.konto, heute - EINLADUNGEN_FENSTER_TAGE],
        |r| r.get(0),
    )?;
    if erstellt >= 2 * z.konfig.einladungen_pro_konto as i64 {
        return Err(Fehler::Grenze("einladungen_monat"));
    }
    conn.execute(
        "INSERT INTO einladungen_erstellt (konto, tag) VALUES (?1, ?2)",
        params![s.konto, heute],
    )?;
    let code = einladung_anlegen(&conn, Some(s.konto), z.jetzt())?;
    let id = pruefen(&code, z.jetzt())
        .map(|h| b64(&h))
        .ok_or(Fehler::Intern)?;
    Ok((
        StatusCode::CREATED,
        Json(
            json!({ "code": code, "id": id, "offen": offen + 1, "max": z.konfig.einladungen_pro_konto }),
        ),
    ))
}

async fn kontaktcode_erstellen(
    State(z): State<Zustand>,
    s: Sitzung,
) -> Result<(StatusCode, Json<Value>), Fehler> {
    let conn = z.db();
    let offen: i64 = conn.query_row(
        "SELECT COUNT(*) FROM kontaktcodes WHERE konto = ?1 AND ablauf_tag >= ?2",
        params![s.konto, z.heute()],
        |r| r.get(0),
    )?;
    if offen >= MAX_KONTAKTCODES {
        return Err(Fehler::Grenze("kontaktcodes_aufgebraucht"));
    }
    let c = erzeugen(z.jetzt(), KONTAKTCODE_STUNDEN);
    conn.execute(
        "INSERT INTO kontaktcodes (hash, konto, ablauf_tag) VALUES (?1, ?2, ?3)",
        params![c.hash, s.konto, c.ablauf_tag],
    )?;
    Ok((StatusCode::CREATED, Json(json!({ "code": c.text }))))
}

#[derive(Deserialize)]
struct Einloesen {
    code: String,
}

async fn kontaktcode_einloesen(
    State(z): State<Zustand>,
    s: Sitzung,
    Eingabe(a): Eingabe<Einloesen>,
) -> Result<Json<Value>, Fehler> {
    let jetzt = z.jetzt();
    z.begrenzer.zaehlen(
        s.konto_schluessel("kontaktcode"),
        grenze::KONTAKTCODE,
        jetzt,
    )?;
    let ungueltig = || Fehler::Abgelehnt("code_ungueltig");
    let h = pruefen(&a.code, jetzt).ok_or_else(ungueltig)?;
    let name: Option<String> = z
        .db()
        .query_row(
            "DELETE FROM kontaktcodes WHERE hash = ?1 AND ablauf_tag >= ?2
             RETURNING (SELECT name FROM konten WHERE id = konto)",
            params![h, db::tag(jetzt)],
            |r| r.get(0),
        )
        .optional()?;
    Ok(Json(json!({ "name": name.ok_or_else(ungueltig)? })))
}

/// A fresh code: its text form and the database values (hash, expiry day).
pub struct NeuerCode {
    pub text: String,
    pub hash: [u8; 32],
    pub ablauf_tag: i64,
}

/// Creates a code that expires `stunden` hours after `jetzt`.
pub fn erzeugen(jetzt: u64, stunden: u64) -> NeuerCode {
    let ablauf = jetzt / 3600 + stunden;
    let mut roh = [0u8; LAENGE];
    roh[..4].copy_from_slice(&(ablauf as u32).to_be_bytes());
    roh[4..].copy_from_slice(&zufall::<16>());
    NeuerCode {
        text: kodieren(&roh),
        hash: hash(&roh),
        ablauf_tag: db::tag(ablauf * 3600),
    }
}

/// Parses a code; returns its hash if well-formed and not yet expired (by its embedded hour).
pub fn pruefen(text: &str, jetzt: u64) -> Option<[u8; 32]> {
    let roh = dekodieren(text)?;
    let ablauf = u32::from_be_bytes(roh[..4].try_into().ok()?) as u64;
    (jetzt / 3600 < ablauf).then(|| hash(&roh))
}

fn kodieren(roh: &[u8]) -> String {
    let mut bits = 0u32;
    let mut anzahl = 0;
    let mut zeichen = Vec::with_capacity(32);
    for &b in roh {
        bits = (bits << 8) | b as u32;
        anzahl += 8;
        while anzahl >= 5 {
            anzahl -= 5;
            zeichen.push(ALPHABET[((bits >> anzahl) & 31) as usize]);
        }
    }
    zeichen
        .chunks(4)
        .map(|g| std::str::from_utf8(g).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("-")
}

/// Separators and invisible characters ignored in a typed or pasted code (R-34): every dash
/// variant (hyphen, non-breaking hyphen, figure/en/em dash, horizontal bar, minus sign, small and
/// fullwidth hyphen-minus), all whitespace, soft hyphen, zero-width characters and BOM.
fn ist_trenner(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '-' | '\u{2010}'..='\u{2015}'
                | '\u{2212}'
                | '\u{FE63}'
                | '\u{FF0D}'
                | '\u{00AD}'
                | '\u{200B}'..='\u{200D}'
                | '\u{2060}'
                | '\u{FEFF}'
        )
}

fn dekodieren(text: &str) -> Option<Vec<u8>> {
    let mut bits = 0u32;
    let mut anzahl = 0;
    let mut roh = Vec::with_capacity(LAENGE);
    for c in text.nfkc().filter(|&c| !ist_trenner(c)) {
        let c = match c.to_ascii_lowercase() {
            'o' => '0',
            'i' | 'l' => '1',
            c => c,
        };
        let wert = ALPHABET.iter().position(|&a| a as char == c)? as u32;
        bits = (bits << 5) | wert;
        anzahl += 5;
        if anzahl >= 8 {
            anzahl -= 8;
            roh.push((bits >> anzahl) as u8);
            if roh.len() > LAENGE {
                return None;
            }
        }
    }
    (anzahl == 0 && matches!(roh.len(), LAENGE | LAENGE_ALT)).then_some(roh)
}

/// Consumes a registration invite inside the caller's transaction.
pub fn einladung_einloesen(conn: &Connection, text: &str, jetzt: u64) -> Result<(), Fehler> {
    let abgelehnt = || Fehler::Abgelehnt("einladung_ungueltig");
    let h = pruefen(text, jetzt).ok_or_else(abgelehnt)?;
    // Reusable reviewer invites count down; the last use deletes the row like a one-time invite.
    if conn.execute(
        "UPDATE einladungen SET nutzungen = nutzungen - 1
         WHERE hash = ?1 AND ablauf_tag >= ?2 AND nutzungen > 1",
        params![h, db::tag(jetzt)],
    )? == 1
    {
        return Ok(());
    }
    let geloescht = conn.execute(
        "DELETE FROM einladungen WHERE hash = ?1 AND ablauf_tag >= ?2",
        params![h, db::tag(jetzt)],
    )?;
    if geloescht == 1 {
        Ok(())
    } else {
        Err(abgelehnt())
    }
}

/// Whether `text` is an open registration invite (not consumed).
pub fn einladung_gueltig(conn: &Connection, text: &str, jetzt: u64) -> Result<bool, Fehler> {
    let Some(h) = pruefen(text, jetzt) else {
        return Ok(false);
    };
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM einladungen WHERE hash = ?1 AND ablauf_tag >= ?2)",
        params![h, db::tag(jetzt)],
        |r| r.get(0),
    )?)
}

/// Operator invite for the App Review test contact (D-30): the one device registered with it
/// skips attestation and gets the level „Gerät mit Warnung“.
pub fn pruefkontakt_einladung_anlegen(conn: &Connection, jetzt: u64) -> Result<String, Fehler> {
    let c = erzeugen(jetzt, EINLADUNG_STUNDEN);
    conn.execute(
        "INSERT INTO einladungen (hash, konto, ablauf_tag, ohne_attestierung) VALUES (?1, NULL, ?2, 1)",
        params![c.hash, c.ablauf_tag],
    )?;
    Ok(c.text)
}

/// Reviewer invites (BA-25 T09) are valid 180 days …
pub const PRUEFER_STUNDEN: u64 = 180 * 24;
/// … and register at most this many accounts (each review round creates a fresh account).
pub const PRUEFER_NUTZUNGEN: i64 = 25;

/// Operator invite for store reviewers (Google Play needs a reusable review access): works for
/// `PRUEFER_NUTZUNGEN` registrations within `PRUEFER_STUNDEN`; attestation stays required.
/// Revoke with `server einladung zurueckziehen <code>`.
pub fn pruefer_einladung_anlegen(conn: &Connection, jetzt: u64) -> Result<String, Fehler> {
    let c = erzeugen(jetzt, PRUEFER_STUNDEN);
    conn.execute(
        "INSERT INTO einladungen (hash, konto, ablauf_tag, nutzungen) VALUES (?1, NULL, ?2, ?3)",
        params![c.hash, c.ablauf_tag, PRUEFER_NUTZUNGEN],
    )?;
    Ok(c.text)
}

/// Tester invites for the closed Play test (BA-25 T09, D-38): the test runs 14 days and starts
/// only when all testers have joined, so the usual 7 days are too short.
pub const TESTER_STUNDEN: u64 = 60 * 24;

/// Operator invite for one tester: single-use, attestation stays required.
pub fn tester_einladung_anlegen(conn: &Connection, jetzt: u64) -> Result<String, Fehler> {
    let c = erzeugen(jetzt, TESTER_STUNDEN);
    conn.execute(
        "INSERT INTO einladungen (hash, konto, ablauf_tag) VALUES (?1, NULL, ?2)",
        params![c.hash, c.ablauf_tag],
    )?;
    Ok(c.text)
}

/// Whether `text` is an open invite that waives attestation (D-30). Only operator invites can.
pub fn einladung_ohne_attestierung(
    conn: &Connection,
    text: &str,
    jetzt: u64,
) -> Result<bool, Fehler> {
    let Some(h) = pruefen(text, jetzt) else {
        return Ok(false);
    };
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM einladungen
                       WHERE hash = ?1 AND ablauf_tag >= ?2 AND konto IS NULL AND ohne_attestierung = 1)",
        params![h, db::tag(jetzt)],
        |r| r.get(0),
    )?)
}

/// Stores a registration invite (`konto` None = operator) and returns its text.
pub fn einladung_anlegen(
    conn: &Connection,
    konto: Option<i64>,
    jetzt: u64,
) -> Result<String, Fehler> {
    let c = erzeugen(jetzt, EINLADUNG_STUNDEN);
    conn.execute(
        "INSERT INTO einladungen (hash, konto, ablauf_tag) VALUES (?1, ?2, ?3)",
        params![c.hash, konto, c.ablauf_tag],
    )?;
    Ok(c.text)
}

/// Operator revoke (BA-17 T02, CLI): deletes an unused invite by code or id regardless of creator,
/// e.g. the operator bootstrap invite. `true` if one was deleted.
pub fn einladung_loeschen(conn: &Connection, code: &str, jetzt: u64) -> Result<bool, Fehler> {
    let h = match einladung_hash(code, jetzt) {
        Ok(h) => h,
        Err(Fehler::NichtGefunden) => return Ok(false),
        Err(e) => return Err(e),
    };
    Ok(conn.execute("DELETE FROM einladungen WHERE hash = ?1", params![h])? == 1)
}

/// Account id behind a username (exact match).
pub fn konto_zu_name(conn: &Connection, name: &str) -> Result<Option<i64>, Fehler> {
    Ok(conn
        .query_row("SELECT id FROM konten WHERE name = ?1", [name], |r| {
            r.get(0)
        })
        .optional()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_rundlauf_und_ablauf() {
        let jetzt = 1_800_000_000;
        let c = erzeugen(jetzt, 24);
        assert_eq!(c.text.len(), 32 + 7);
        assert_eq!(pruefen(&c.text, jetzt), Some(c.hash));
        let gross = c.text.to_uppercase().replace('-', " ");
        assert_eq!(pruefen(&gross, jetzt), Some(c.hash));
        // Pasted or auto-corrected dashes, odd spaces and fullwidth characters (R-34).
        for strich in [
            "\u{2212}",
            "\u{2013}",
            "\u{2014}",
            "\u{2010}",
            "\u{2011}",
            "\u{FE63}",
            "\u{FF0D}",
            " \u{2013} ",
            "\u{00A0}",
            "\u{200B}",
        ] {
            let text = c.text.replace('-', strich);
            assert_eq!(pruefen(&text, jetzt), Some(c.hash), "{text:?}");
        }
        let breit: String = format!(" {}\n", c.text.to_uppercase())
            .chars()
            .map(|z| match z {
                'A'..='Z' => char::from_u32(z as u32 - 'A' as u32 + 0xFF21).unwrap(),
                '0'..='9' => char::from_u32(z as u32 - '0' as u32 + 0xFF10).unwrap(),
                z => z,
            })
            .collect();
        assert_eq!(pruefen(&breit, jetzt), Some(c.hash));
        assert_eq!(pruefen(&c.text.replace('-', "_"), jetzt), None);
        assert_eq!(pruefen(&c.text, jetzt + 23 * 3600), Some(c.hash));
        assert_eq!(pruefen(&c.text, jetzt + 24 * 3600 + 3600), None);
        assert_eq!(pruefen("kurz", jetzt), None);
        assert!(c.ablauf_tag >= db::tag(jetzt + 24 * 3600));
        // One character more or less is malformed, not a shorter code.
        assert_eq!(pruefen(&c.text[..c.text.len() - 1], jetzt), None);
        assert_eq!(pruefen(&format!("{}0", c.text), jetzt), None);
    }

    #[test]
    fn alte_codes_bleiben_gueltig() {
        // 15-byte code as issued before PB-12: expiry hour + 11 random bytes.
        let jetzt = 1_800_000_000u64;
        let mut roh = [7u8; LAENGE_ALT];
        roh[..4].copy_from_slice(&((jetzt / 3600 + 24) as u32).to_be_bytes());
        let text = kodieren(&roh);
        assert_eq!(text.len(), 24 + 5);
        assert_eq!(pruefen(&text, jetzt), Some(hash(&roh)));
    }

    #[test]
    fn tester_einladung_einmalig_und_60_tage() {
        let conn = db::im_speicher().unwrap();
        let jetzt = 1_800_000_000u64;
        let c = tester_einladung_anlegen(&conn, jetzt).unwrap();
        assert!(!einladung_ohne_attestierung(&conn, &c, jetzt).unwrap());
        assert!(einladung_gueltig(&conn, &c, jetzt + 59 * 86400).unwrap());
        assert!(!einladung_gueltig(&conn, &c, jetzt + 60 * 86400).unwrap());
        einladung_einloesen(&conn, &c, jetzt + 59 * 86400).unwrap();
        assert!(einladung_einloesen(&conn, &c, jetzt + 59 * 86400).is_err());
    }

    #[test]
    fn pruefer_einladung_mehrfach_nutzbar() {
        let conn = db::im_speicher().unwrap();
        let jetzt = 1_800_000_000u64;
        let code = pruefer_einladung_anlegen(&conn, jetzt).unwrap();
        // Valid for 180 days, then gone.
        assert!(einladung_gueltig(&conn, &code, jetzt + (PRUEFER_STUNDEN - 1) * 3600).unwrap());
        assert!(!einladung_gueltig(&conn, &code, jetzt + (PRUEFER_STUNDEN + 1) * 3600).unwrap());
        for _ in 0..PRUEFER_NUTZUNGEN {
            einladung_einloesen(&conn, &code, jetzt).unwrap();
        }
        assert!(einladung_einloesen(&conn, &code, jetzt).is_err());
        assert!(!einladung_gueltig(&conn, &code, jetzt).unwrap());
        // Ordinary invites stay single-use and can be revoked.
        let einmal = einladung_anlegen(&conn, None, jetzt).unwrap();
        einladung_einloesen(&conn, &einmal, jetzt).unwrap();
        assert!(einladung_einloesen(&conn, &einmal, jetzt).is_err());
        let p2 = pruefer_einladung_anlegen(&conn, jetzt).unwrap();
        einladung_einloesen(&conn, &p2, jetzt).unwrap();
        assert!(einladung_loeschen(&conn, &p2, jetzt).unwrap());
        assert!(!einladung_gueltig(&conn, &p2, jetzt).unwrap());
    }
}
