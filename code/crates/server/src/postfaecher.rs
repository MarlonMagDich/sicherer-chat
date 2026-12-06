//! Mailbox storage for the relay (split from `relais.rs`, BA-13 T06): deposit into device
//! inboxes and contact-request mailboxes, fetch windows, read cursors and acks in SQLite.

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::{Value, json};

use crate::db::art;
use crate::ordnung::Fenster;
use crate::relais::Postfach;
use crate::{Fehler, b64, einladungen};

const MAX_ABHOLEN_ANZAHL: i64 = 100;
const MAX_ABHOLEN_BYTES: usize = 4 * 1024 * 1024;

/// Deposits into a device inbox addressed by SHA-256 of its token.
pub fn geraet_einwerfen(
    conn: &mut Connection,
    adresse: &[u8; 32],
    daten: &[u8],
    heute: i64,
) -> Result<i64, Fehler> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let seq: i64 = tx
        .query_row(
            "UPDATE geraete_postfaecher SET naechste_seq = naechste_seq + 1 WHERE token_hash = ?1
             RETURNING naechste_seq - 1",
            [adresse],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(Fehler::NichtGefunden)?;
    einfuegen(&tx, art::GERAET, adresse, seq, daten, 1, heute)?;
    tx.commit()?;
    Ok(seq)
}

/// Deposits a contact request for the account `name`; all its devices are expected to fetch it.
pub fn anfrage_einwerfen(
    conn: &mut Connection,
    name: &str,
    daten: &[u8],
    heute: i64,
) -> Result<(i64, i64), Fehler> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let konto = einladungen::konto_zu_name(&tx, name)?.ok_or(Fehler::NichtGefunden)?;
    let geraete: i64 = tx.query_row(
        "SELECT COUNT(*) FROM geraete WHERE konto = ?1",
        [konto],
        |r| r.get(0),
    )?;
    let seq: i64 = tx.query_row(
        "UPDATE anfrage_postfaecher SET naechste_seq = naechste_seq + 1 WHERE konto = ?1
         RETURNING naechste_seq - 1",
        [konto],
        |r| r.get(0),
    )?;
    einfuegen(
        &tx,
        art::ANFRAGE,
        &konto.to_be_bytes(),
        seq,
        daten,
        geraete.max(1),
        heute,
    )?;
    tx.commit()?;
    Ok((konto, seq))
}

/// Deletes items and read marks of the device inboxes of account `konto` (only device `geraet`
/// if given) before the account or device row goes (PB-09). Whole account: also its
/// contact-request mailbox; single device: only its read mark there. Caller's transaction.
pub fn postfaecher_entfernen(
    conn: &Connection,
    konto: i64,
    geraet: Option<i64>,
) -> Result<(), Fehler> {
    let eingaenge =
        "SELECT p.token_hash FROM geraete_postfaecher p JOIN geraete g ON g.id = p.geraet
                     WHERE g.konto = ?2 AND (?3 IS NULL OR g.id = ?3)";
    for tabelle in ["nachrichten", "lesemarken"] {
        conn.execute(
            &format!("DELETE FROM {tabelle} WHERE art = ?1 AND postfach IN ({eingaenge})"),
            params![art::GERAET, konto, geraet],
        )?;
    }
    let anfrage = konto.to_be_bytes();
    match geraet {
        None => {
            for tabelle in ["nachrichten", "lesemarken"] {
                conn.execute(
                    &format!("DELETE FROM {tabelle} WHERE art = ?1 AND postfach = ?2"),
                    params![art::ANFRAGE, anfrage],
                )?;
            }
        }
        Some(g) => {
            conn.execute(
                "DELETE FROM lesemarken WHERE art = ?1 AND postfach = ?2 AND leser = ?3",
                params![art::ANFRAGE, anfrage, g.to_be_bytes()],
            )?;
        }
    }
    Ok(())
}

fn einfuegen(
    conn: &Connection,
    art: i64,
    postfach: &[u8],
    seq: i64,
    daten: &[u8],
    erwartet: i64,
    heute: i64,
) -> Result<(), Fehler> {
    conn.execute(
        "INSERT INTO nachrichten (art, postfach, seq, daten, erwartet, tag)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![art, postfach, seq, daten, erwartet, heute],
    )?;
    Ok(())
}

/// The reader's cursor (last acknowledged seq, 0 if none).
pub fn cursor(conn: &Connection, p: &Postfach, leser: Option<&[u8]>) -> Result<i64, Fehler> {
    let Some(leser) = leser else { return Ok(0) };
    Ok(conn
        .query_row(
            "SELECT bis FROM lesemarken WHERE art = ?1 AND postfach = ?2 AND leser = ?3",
            params![p.art, p.schluessel, leser],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0))
}

/// Items with `seq > ab`, at most 100 or ~4 MiB; second value: more are waiting.
/// Group mailboxes: only items inside the token's epoch window; `mehr` is also set when items
/// of later epochs wait (the reader processes the commit, then fetches with the new token).
pub fn abholen(
    conn: &Connection,
    p: &Postfach,
    ab: i64,
    fenster: Option<Fenster>,
) -> Result<(Vec<Value>, bool), Fehler> {
    let (von, bis) = fenster.map_or((i64::MIN, None), |f| (f.von, f.bis));
    let bis_wert = bis.unwrap_or(i64::MAX);
    let mut abfrage = conn.prepare(
        "SELECT seq, epoche, ist_commit, daten FROM nachrichten
         WHERE art = ?1 AND postfach = ?2 AND seq > ?3
           AND (epoche IS NULL OR (epoche >= ?5 AND epoche <= ?6))
         ORDER BY seq LIMIT ?4",
    )?;
    let mut zeilen = abfrage.query(params![
        p.art,
        p.schluessel,
        ab,
        MAX_ABHOLEN_ANZAHL + 1,
        von,
        bis_wert
    ])?;
    let mut eintraege = Vec::new();
    let mut bytes = 0;
    let mut mehr = false;
    while let Some(z) = zeilen.next()? {
        let daten: Vec<u8> = z.get(3)?;
        if eintraege.len() as i64 == MAX_ABHOLEN_ANZAHL
            || (!eintraege.is_empty() && bytes + daten.len() > MAX_ABHOLEN_BYTES)
        {
            mehr = true;
            break;
        }
        bytes += daten.len();
        let mut e = json!({ "seq": z.get::<_, i64>(0)?, "daten": b64(&daten) });
        if p.art == art::GRUPPE {
            e["epoche"] = json!(z.get::<_, Option<i64>>(1)?);
            e["commit"] = json!(z.get::<_, bool>(2)?);
        }
        eintraege.push(e);
    }
    if let (Some(b), false) = (bis, mehr) {
        mehr = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM nachrichten
                           WHERE art = ?1 AND postfach = ?2 AND seq > ?3 AND epoche > ?4)",
            params![p.art, p.schluessel, ab, b],
            |r| r.get(0),
        )?;
    }
    Ok((eintraege, mehr))
}

/// Group mailbox: every item with `seq <=` this value is gone – acknowledged by all expected
/// readers (or, after `CHAT_AUFBEWAHRUNG_TAGE`, expired). Senders show „zugestellt“ from it.
pub fn zugestellt_bis(conn: &Connection, p: &Postfach) -> Result<i64, Fehler> {
    let aeltestes: Option<i64> = conn.query_row(
        "SELECT MIN(seq) FROM nachrichten WHERE art = ?1 AND postfach = ?2",
        params![p.art, p.schluessel],
        |r| r.get(0),
    )?;
    match aeltestes {
        Some(s) => Ok(s - 1),
        None => letzte_seq(conn, p),
    }
}

/// Highest sequence number handed out so far in a mailbox.
fn letzte_seq(conn: &Connection, p: &Postfach) -> Result<i64, Fehler> {
    let zeile = match p.art {
        art::GRUPPE => conn.query_row(
            "SELECT naechste_seq - 1 FROM gruppen_postfaecher WHERE id = ?1",
            [&p.schluessel],
            |r| r.get(0),
        ),
        art::GERAET => conn.query_row(
            "SELECT naechste_seq - 1 FROM geraete_postfaecher WHERE token_hash = ?1",
            [&p.schluessel],
            |r| r.get(0),
        ),
        _ => {
            let konto = <[u8; 8]>::try_from(p.schluessel.as_slice())
                .map(i64::from_be_bytes)
                .map_err(|_| Fehler::NichtGefunden)?;
            conn.query_row(
                "SELECT naechste_seq - 1 FROM anfrage_postfaecher WHERE konto = ?1",
                [konto],
                |r| r.get(0),
            )
        }
    };
    zeile.optional()?.ok_or(Fehler::NichtGefunden)
}

/// Moves the reader's cursor to `bis` and deletes every item that all expected readers have
/// acknowledged. Returns the number of deleted items.
pub fn quittieren(
    conn: &mut Connection,
    p: &Postfach,
    leser: &[u8],
    bis: i64,
    fenster: Option<Fenster>,
    heute: i64,
) -> Result<usize, Fehler> {
    if bis < 0 {
        return Err(Fehler::Ungueltig("bis"));
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Never acknowledge items that do not exist yet.
    let bis = bis.min(letzte_seq(&tx, p)?);
    // The read mark keeps the union of the windows of the tokens this reader used: an ack counts
    // only for items of those epochs (a later member does not count for older items, a removed
    // one not for newer ones).
    let (von, bis_epoche) = fenster.map_or((0, None), |f| (f.von, f.bis));
    tx.execute(
        "INSERT INTO lesemarken (art, postfach, leser, bis, tag, von_epoche, bis_epoche)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(art, postfach, leser) DO UPDATE
         SET bis = max(bis, excluded.bis), tag = excluded.tag,
             von_epoche = min(von_epoche, excluded.von_epoche),
             bis_epoche = CASE WHEN bis_epoche IS NULL OR excluded.bis_epoche IS NULL THEN NULL
                               ELSE max(bis_epoche, excluded.bis_epoche) END",
        params![p.art, p.schluessel, leser, bis, heute, von, bis_epoche],
    )?;
    let geloescht = tx.execute(
        "DELETE FROM nachrichten AS n WHERE n.art = ?1 AND n.postfach = ?2 AND n.seq <= ?3
         AND n.erwartet <= (SELECT COUNT(*) FROM lesemarken l
                            WHERE l.art = ?1 AND l.postfach = ?2 AND l.bis >= n.seq
                              AND (n.epoche IS NULL OR (l.von_epoche <= n.epoche
                                   AND (l.bis_epoche IS NULL OR l.bis_epoche >= n.epoche))))",
        params![p.art, p.schluessel, bis],
    )?;
    tx.commit()?;
    Ok(geloescht)
}
