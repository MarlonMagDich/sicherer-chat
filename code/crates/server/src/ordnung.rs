//! MLS delivery-service ordering for group mailboxes (RFC 9420 §14: the DS orders handshake
//! messages). The mailbox stores the group's current epoch. A commit for epoch n is accepted only
//! while the mailbox is at epoch n: the first one wins and moves the mailbox to n + 1, every
//! later commit for n is rejected with `epoche_veraltet` (and the current epoch), so its sender
//! drops its pending commit, fetches the winner and retries. Application messages are tagged
//! with the epoch they were encrypted in. Check and insert run in one immediate SQLite
//! transaction, so concurrent deposits cannot both win.
//!
//! What the server cannot check (PB-01, BA-13): commits are MLS `PrivateMessage`s, opaque
//! ciphertext to the server, so it can neither verify that a deposit flagged `commit` is a valid
//! commit of a current member nor that `neuer_token` belongs to the resulting epoch. Any holder
//! of a current delivery token can therefore win the ordering with a bogus commit and rotate the
//! token. The defence therefore lives in the clients (PB-01 fix in `kern`/`web`): they validate
//! every commit with MLS (signatures, membership and confirmation tags) and must be able to
//! recover from a bogus commit that won the ordering. The server only guarantees a total order
//! and the token epoch windows; it never sees group membership or keys.

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use crate::{Fehler, db, hash};

/// Max devices that may be expected to fetch one item (50 accounts × several devices).
pub const MAX_ERWARTET: i64 = 500;

/// A group deposit.
pub struct Einwurf<'a> {
    pub postfach: &'a [u8; 32],
    pub token: &'a [u8],
    pub epoche: i64,
    pub commit: bool,
    /// Commit only: token for the new epoch (the old one stays valid for the retention period).
    pub neuer_token: Option<&'a [u8]>,
    pub erwartet: i64,
    pub daten: &'a [u8],
}

/// Result of an accepted group deposit.
#[derive(Debug, PartialEq, Eq)]
pub struct Angenommen {
    pub seq: i64,
    /// Mailbox epoch after the deposit.
    pub epoche: i64,
}

/// Checks a group delivery token; `NichtGefunden` for unknown mailbox or wrong token (same
/// answer, so tokens cannot be probed per mailbox).
pub fn token_pruefen(
    conn: &Connection,
    postfach: &[u8; 32],
    token: &[u8],
) -> Result<Fenster, Fehler> {
    conn.query_row(
        "SELECT von_epoche, bis_epoche FROM gruppen_token WHERE token_hash = ?1 AND postfach = ?2",
        params![hash(token), postfach],
        |r| {
            Ok(Fenster {
                von: r.get(0)?,
                bis: r.get(1)?,
            })
        },
    )
    .optional()?
    .ok_or(Fehler::NichtGefunden)
}

/// Epochs a delivery token was current in (`bis` = `None` while it is the current token).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fenster {
    pub von: i64,
    pub bis: Option<i64>,
}

impl Fenster {
    pub fn enthaelt(&self, epoche: i64) -> bool {
        epoche >= self.von && self.bis.is_none_or(|b| epoche <= b)
    }
}

/// Creates a group mailbox at `epoche` with its first delivery token.
pub fn anlegen(
    conn: &mut Connection,
    postfach: &[u8; 32],
    token: &[u8],
    epoche: i64,
    heute: i64,
) -> Result<(), Fehler> {
    if !(16..=64).contains(&token.len()) {
        return Err(Fehler::Ungueltig("token"));
    }
    if epoche < 0 {
        return Err(Fehler::Ungueltig("epoche"));
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let vorhanden: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM gruppen_postfaecher WHERE id = ?1)
             OR EXISTS(SELECT 1 FROM gruppen_token WHERE token_hash = ?2)",
        params![postfach, hash(token)],
        |r| r.get(0),
    )?;
    if vorhanden {
        return Err(Fehler::Grenze("postfach_existiert"));
    }
    tx.execute(
        "INSERT INTO gruppen_postfaecher (id, epoche, tag) VALUES (?1, ?2, ?3)",
        params![postfach, epoche, heute],
    )?;
    tx.execute(
        "INSERT INTO gruppen_token (token_hash, postfach, von_epoche) VALUES (?1, ?2, ?3)",
        params![hash(token), postfach, epoche],
    )?;
    tx.commit()?;
    Ok(())
}

/// Deposits into a group mailbox with commit ordering (one transaction).
pub fn einwerfen(conn: &mut Connection, e: &Einwurf, heute: i64) -> Result<Angenommen, Fehler> {
    if !(1..=MAX_ERWARTET).contains(&e.erwartet) {
        return Err(Fehler::Ungueltig("erwartet"));
    }
    if e.neuer_token.is_some_and(|t| !(16..=64).contains(&t.len())) {
        return Err(Fehler::Ungueltig("token"));
    }
    if e.neuer_token.is_some() && !e.commit {
        return Err(Fehler::Ungueltig("neuer_token"));
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let fenster = token_pruefen(&tx, e.postfach, e.token)?;
    let (epoche, seq): (i64, i64) = tx
        .query_row(
            "SELECT epoche, naechste_seq FROM gruppen_postfaecher WHERE id = ?1",
            [e.postfach],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or(Fehler::NichtGefunden)?;
    // A replaced token (e.g. of a removed member) cannot deposit after its last epoch.
    if fenster.bis.is_some_and(|b| e.epoche > b) {
        return Err(Fehler::EpocheVeraltet(epoche));
    }
    let neue_epoche = if e.commit {
        if e.epoche != epoche {
            return Err(Fehler::EpocheVeraltet(epoche));
        }
        epoche + 1
    } else {
        // Members lagging behind may still send in an older epoch; a future epoch is invalid.
        if e.epoche > epoche || e.epoche < 0 {
            return Err(Fehler::Ungueltig("epoche"));
        }
        epoche
    };
    tx.execute(
        "INSERT INTO nachrichten (art, postfach, seq, epoche, ist_commit, daten, erwartet, tag)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            db::art::GRUPPE,
            e.postfach,
            seq,
            e.epoche,
            e.commit,
            e.daten,
            e.erwartet,
            heute
        ],
    )?;
    tx.execute(
        "UPDATE gruppen_postfaecher SET epoche = ?2, naechste_seq = ?3, tag = ?4 WHERE id = ?1",
        params![e.postfach, neue_epoche, seq + 1, heute],
    )?;
    if let Some(neu) = e.neuer_token {
        tx.execute(
            "UPDATE gruppen_token SET abgeloest_tag = ?2, bis_epoche = ?3
             WHERE postfach = ?1 AND bis_epoche IS NULL",
            params![e.postfach, heute, e.epoche],
        )?;
        tx.execute(
            "INSERT INTO gruppen_token (token_hash, postfach, von_epoche) VALUES (?1, ?2, ?3)
             ON CONFLICT(token_hash) DO NOTHING",
            params![hash(neu), e.postfach, neue_epoche],
        )?;
    }
    tx.commit()?;
    Ok(Angenommen {
        seq,
        epoche: neue_epoche,
    })
}

/// Deletes a group mailbox with its tokens, deposits and read marks (contact deleted). Needs a
/// valid delivery token, like any deposit; unknown mailbox or wrong token → `NichtGefunden`.
pub fn loeschen(conn: &mut Connection, postfach: &[u8; 32], token: &[u8]) -> Result<(), Fehler> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Only a current member (current token) may delete the mailbox.
    if token_pruefen(&tx, postfach, token)?.bis.is_some() {
        return Err(Fehler::NichtGefunden);
    }
    tx.execute(
        "DELETE FROM nachrichten WHERE art = ?1 AND postfach = ?2",
        params![db::art::GRUPPE, postfach],
    )?;
    tx.execute(
        "DELETE FROM lesemarken WHERE art = ?1 AND postfach = ?2",
        params![db::art::GRUPPE, postfach],
    )?;
    tx.execute("DELETE FROM gruppen_token WHERE postfach = ?1", [postfach])?;
    tx.execute("DELETE FROM gruppen_postfaecher WHERE id = ?1", [postfach])?;
    tx.commit()?;
    Ok(())
}

/// Records activity (fetch) on a group mailbox: `tag` is the last day with a deposit or fetch;
/// mailboxes without items and without activity for [`RUHE_TAGE`] are deleted (PB-08).
pub fn aktiv(conn: &Connection, postfach: &[u8], heute: i64) -> Result<(), Fehler> {
    conn.execute(
        "UPDATE gruppen_postfaecher SET tag = ?2 WHERE id = ?1 AND tag < ?2",
        params![postfach, heute],
    )?;
    Ok(())
}

/// Idle group mailboxes expire after this many days (as key packages: a device away that long
/// has to be re-added anyway).
pub const RUHE_TAGE: i64 = 60;

/// Deletes group mailboxes without items and without activity since `grenze` (inclusive),
/// with their tokens and read marks. Returns the number of mailboxes.
pub fn ruhende_loeschen(conn: &Connection, grenze: i64) -> Result<usize, Fehler> {
    let leer = "SELECT id FROM gruppen_postfaecher g WHERE g.tag <= ?2 AND NOT EXISTS
                (SELECT 1 FROM nachrichten n WHERE n.art = ?1 AND n.postfach = g.id)";
    conn.execute(
        &format!("DELETE FROM lesemarken WHERE art = ?1 AND postfach IN ({leer})"),
        params![db::art::GRUPPE, grenze],
    )?;
    Ok(conn.execute(
        &format!("DELETE FROM gruppen_postfaecher WHERE id IN ({leer})"),
        params![db::art::GRUPPE, grenze],
    )?)
}

/// Current epoch of a group mailbox.
pub fn epoche(conn: &Connection, postfach: &[u8]) -> Result<i64, Fehler> {
    conn.query_row(
        "SELECT epoche FROM gruppen_postfaecher WHERE id = ?1",
        [postfach],
        |r| r.get(0),
    )
    .optional()?
    .ok_or(Fehler::NichtGefunden)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn einwurf<'a>(p: &'a [u8; 32], t: &'a [u8], epoche: i64, commit: bool) -> Einwurf<'a> {
        Einwurf {
            postfach: p,
            token: t,
            epoche,
            commit,
            neuer_token: None,
            erwartet: 2,
            daten: b"x",
        }
    }

    #[test]
    fn loeschen_nur_mit_token() {
        let mut c = db::im_speicher().unwrap();
        let p = [8u8; 32];
        let t = [3u8; 32];
        anlegen(&mut c, &p, &t, 1, 0).unwrap();
        einwerfen(&mut c, &einwurf(&p, &t, 1, false), 0).unwrap();
        assert_eq!(loeschen(&mut c, &p, &[4u8; 32]), Err(Fehler::NichtGefunden));
        loeschen(&mut c, &p, &t).unwrap();
        assert_eq!(epoche(&c, &p), Err(Fehler::NichtGefunden));
        let rest: i64 = c
            .query_row(
                "SELECT (SELECT COUNT(*) FROM nachrichten) + (SELECT COUNT(*) FROM gruppen_token)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(rest, 0);
        assert_eq!(loeschen(&mut c, &p, &t), Err(Fehler::NichtGefunden));
        // The id is free again (a new group would derive another one anyway).
        anlegen(&mut c, &p, &t, 1, 0).unwrap();
    }

    #[test]
    fn erster_commit_gewinnt() {
        let mut c = db::im_speicher().unwrap();
        let p = [7u8; 32];
        let t = [1u8; 32];
        anlegen(&mut c, &p, &t, 1, 0).unwrap();
        assert_eq!(
            anlegen(&mut c, &p, &[2u8; 32], 1, 0),
            Err(Fehler::Grenze("postfach_existiert"))
        );
        let a = einwerfen(&mut c, &einwurf(&p, &t, 1, true), 0).unwrap();
        assert_eq!(a, Angenommen { seq: 1, epoche: 2 });
        assert_eq!(
            einwerfen(&mut c, &einwurf(&p, &t, 1, true), 0),
            Err(Fehler::EpocheVeraltet(2))
        );
        // Application messages: current and older epochs ok, future rejected.
        assert_eq!(
            einwerfen(&mut c, &einwurf(&p, &t, 2, false), 0)
                .unwrap()
                .seq,
            2
        );
        assert_eq!(
            einwerfen(&mut c, &einwurf(&p, &t, 1, false), 0)
                .unwrap()
                .seq,
            3
        );
        assert_eq!(
            einwerfen(&mut c, &einwurf(&p, &t, 3, false), 0),
            Err(Fehler::Ungueltig("epoche"))
        );
        assert_eq!(
            einwerfen(&mut c, &einwurf(&p, &t, 2, true), 0)
                .unwrap()
                .epoche,
            3
        );
        assert_eq!(
            einwerfen(&mut c, &einwurf(&p, &[9u8; 32], 3, false), 0),
            Err(Fehler::NichtGefunden)
        );
    }

    #[test]
    fn tokenwechsel_alte_bleiben_gueltig() {
        let mut c = db::im_speicher().unwrap();
        let p = [7u8; 32];
        let t1 = [1u8; 32];
        let t2 = [2u8; 32];
        let t3 = [3u8; 32];
        anlegen(&mut c, &p, &t1, 0, 0).unwrap();
        for (alt, neu, ep) in [(&t1, &t2, 0), (&t2, &t3, 1)] {
            let mut e = einwurf(&p, alt, ep, true);
            e.neuer_token = Some(neu);
            einwerfen(&mut c, &e, 0).unwrap();
        }
        for t in [&t1, &t2, &t3] {
            token_pruefen(&c, &p, t).unwrap();
        }
        // A device two epochs behind gets epoche_veraltet with its old token, not "unknown".
        assert_eq!(
            einwerfen(&mut c, &einwurf(&p, &t1, 0, true), 0),
            Err(Fehler::EpocheVeraltet(2))
        );
    }
}
