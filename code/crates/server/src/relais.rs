//! Mailbox relay over WebSocket `/api/ws` (MLS delivery service).
//!
//! JSON text frames, binary values base64url. Every request may carry an `id` that the reply
//! echoes. The first request must be `anmelden`. Deposits carry no sender identity and the
//! server stores none; items are opaque padded ciphertext.
//!
//! Mailboxes (`ziel`):
//! - `gruppe`: `postfach` (32-byte random id) + delivery `token`; deposit/fetch/ack need the
//!   token. Ordering of commits: see `ordnung.rs`.
//! - `geraet`: device inbox. Deposit by its public address `postfach` = SHA-256(inbox token)
//!   (from the directory); fetch/ack by the owning device with the inbox `token` itself.
//! - `anfrage`: contact-request mailbox of an account. Deposit by exact `name`; fetch/ack by
//!   any device of the account.
//!
//! Requests (`typ`):
//! - `anmelden {sitzung}`
//! - `gruppe_anlegen {postfach, token, epoche}`
//! - `gruppe_loeschen {postfach, token}`: deletes the group mailbox with all its items (contact
//!   deleted); any member holding a token may do it, as it could also flood the mailbox.
//! - `einwerfen {ziel, …, daten}`; group: `epoche, commit, erwartet, neuer_token?` → `seq`
//!   (+ new `epoche` for commits) or `epoche_veraltet` with the current `epoche`
//! - `abholen {ziel, …, leser?, ab?}` → `eintraege [{seq, epoche?, commit?, daten}], mehr`;
//!   items with `seq > ab` (default: the reader's cursor); group: + mailbox `epoche` and
//!   `zugestellt_bis` (all items up to it are gone). Subscribes to `neu` pushes.
//! - `quittieren {ziel, …, leser?, bis}`: moves the reader's cursor; an item is deleted as soon
//!   as `erwartet` distinct readers have acknowledged it (group: then a `neu` push).
//!
//! Readers: device and request mailboxes use the device itself; group readers send a random
//! per-device `leser` id (16–32 bytes) so acknowledgements are counted once per device without
//! the server learning who reads.

use std::collections::HashSet;

use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message, Utf8Bytes, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use axum::routing::get;
use futures_util::{SinkExt, StreamExt};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;

use crate::begrenzung::grenze;
use crate::db::art;
use crate::konto::Sitzung;
use crate::ordnung::{self, Einwurf, Fenster};
use crate::{Fehler, Zustand, aus_b64, aus_b64_fest, b64, einladungen, hash, push};

/// Application messages: largest padding bucket (256 KiB) plus MLS framing overhead.
pub const MAX_ANWENDUNG: usize = 256 * 1024 + 4 * 1024;
/// Commits, Welcome envelopes and contact requests (ratchet trees of large groups).
pub const MAX_STEUERUNG: usize = 2 * 1024 * 1024;
/// Max WebSocket message: base64 of the largest item plus JSON.
pub const MAX_WS: usize = MAX_STEUERUNG * 4 / 3 + 64 * 1024;
const MAX_ABHOLEN_ANZAHL: i64 = 100;
const MAX_ABHOLEN_BYTES: usize = 4 * 1024 * 1024;

pub fn routen() -> Router<Zustand> {
    Router::new().route("/api/ws", get(ws))
}

async fn ws(State(z): State<Zustand>, upgrade: WebSocketUpgrade) -> Response {
    upgrade
        .max_message_size(MAX_WS)
        .max_frame_size(MAX_WS)
        .on_upgrade(move |socket| verbindung(z, socket))
}

/// One mailbox from a reader's point of view.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Postfach {
    pub art: i64,
    pub schluessel: Vec<u8>,
}

/// Request frame (flat; fields are checked per `typ` / `ziel`).
#[derive(Deserialize, Default)]
struct Befehl {
    id: Option<Value>,
    typ: String,
    sitzung: Option<String>,
    ziel: Option<String>,
    postfach: Option<String>,
    token: Option<String>,
    name: Option<String>,
    leser: Option<String>,
    epoche: Option<i64>,
    commit: Option<bool>,
    erwartet: Option<i64>,
    neuer_token: Option<String>,
    daten: Option<String>,
    ab: Option<i64>,
    bis: Option<i64>,
}

struct Verbindung {
    sitzung: Option<String>,
    abos: HashSet<Postfach>,
    /// Logged-in device is online: no push wake-ups meanwhile (BA-09).
    anwesend: Option<push::Anwesenheit>,
}

async fn verbindung(z: Zustand, socket: WebSocket) {
    let (mut senden, mut empfangen) = socket.split();
    let mut neu = z.neu.subscribe();
    let mut v = Verbindung {
        sitzung: None,
        abos: HashSet::new(),
        anwesend: None,
    };
    loop {
        let antwort = tokio::select! {
            m = empfangen.next() => match m {
                Some(Ok(Message::Text(t))) => Some(bearbeiten(&z, &mut v, t.as_str())),
                Some(Ok(Message::Binary(_))) => Some(Fehler::Ungueltig("text").json()),
                Some(Ok(_)) => None,
                Some(Err(_)) | None => break,
            },
            n = neu.recv() => match n {
                Ok(p) if v.abos.contains(&p) => {
                    // A removed device or ended session gets no further hints (BA-09).
                    let gueltig = v
                        .sitzung
                        .as_deref()
                        .is_some_and(|t| Sitzung::pruefen(&z, t).is_ok());
                    if !gueltig {
                        break;
                    }
                    Some(hinweis(&p))
                }
                Ok(_) => None,
                // Missed notifications: tell the client to re-check every subscription.
                Err(RecvError::Lagged(_)) => {
                    let alle: Vec<Postfach> = v.abos.iter().cloned().collect();
                    for p in &alle {
                        if senden.send(text(hinweis(p))).await.is_err() {
                            return;
                        }
                    }
                    None
                }
                Err(RecvError::Closed) => break,
            },
        };
        if let Some(a) = antwort
            && senden.send(text(a)).await.is_err()
        {
            break;
        }
    }
}

fn text(v: Value) -> Message {
    Message::Text(Utf8Bytes::from(v.to_string()))
}

fn hinweis(p: &Postfach) -> Value {
    match p.art {
        art::GRUPPE => json!({ "typ": "neu", "ziel": "gruppe", "postfach": b64(&p.schluessel) }),
        art::GERAET => json!({ "typ": "neu", "ziel": "geraet" }),
        _ => json!({ "typ": "neu", "ziel": "anfrage" }),
    }
}

fn bearbeiten(z: &Zustand, v: &mut Verbindung, text: &str) -> Value {
    let befehl: Befehl = match serde_json::from_str(text) {
        Ok(b) => b,
        Err(_) => return Fehler::Ungueltig("json").json(),
    };
    let id = befehl.id.clone();
    let mut antwort = match ausfuehren(z, v, &befehl) {
        Ok(mut a) => {
            a["ok"] = json!(true);
            a
        }
        Err(f) => f.json(),
    };
    if let Some(id) = id {
        antwort["id"] = id;
    }
    antwort
}

fn feld<'a>(wert: &'a Option<String>, name: &'static str) -> Result<&'a str, Fehler> {
    wert.as_deref().ok_or(Fehler::Ungueltig(name))
}

fn ausfuehren(z: &Zustand, v: &mut Verbindung, b: &Befehl) -> Result<Value, Fehler> {
    if b.typ == "anmelden" {
        let token = feld(&b.sitzung, "sitzung")?;
        let s = Sitzung::pruefen(z, token)?;
        v.sitzung = Some(token.to_string());
        v.anwesend = None;
        v.anwesend = Some(push::Verteiler::anwesend(z, s.geraet));
        return Ok(json!({}));
    }
    // Re-checked per request, so logout and expiry take effect on open connections.
    let s = Sitzung::pruefen(z, v.sitzung.as_deref().ok_or(Fehler::NichtAngemeldet)?)?;
    let heute = z.heute();
    match b.typ.as_str() {
        "gruppe_anlegen" => {
            let postfach: [u8; 32] = aus_b64_fest(feld(&b.postfach, "postfach")?)?;
            let token = aus_b64(feld(&b.token, "token")?)?;
            let epoche = b.epoche.ok_or(Fehler::Ungueltig("epoche"))?;
            ordnung::anlegen(&mut z.db(), &postfach, &token, epoche, heute)?;
            Ok(json!({}))
        }
        "gruppe_loeschen" => {
            let postfach: [u8; 32] = aus_b64_fest(feld(&b.postfach, "postfach")?)?;
            let token = aus_b64(feld(&b.token, "token")?)?;
            ordnung::loeschen(&mut z.db(), &postfach, &token)?;
            Ok(json!({}))
        }
        "einwerfen" => {
            z.begrenzer
                .zaehlen(s.schluessel("einwurf"), grenze::EINWURF, z.jetzt())?;
            einwerfen(z, &s, b, heute)
        }
        "abholen" => {
            let (p, leser, fenster) = leser_postfach(z, &s, b)?;
            let conn = z.db();
            let fenster = fenster_mit_lesemarke(&conn, &p, leser.as_deref(), fenster)?;
            let ab = match b.ab {
                Some(ab) => ab,
                None => cursor(&conn, &p, leser.as_deref())?,
            };
            let (eintraege, mehr) = abholen(&conn, &p, ab, fenster)?;
            let mut a = json!({ "eintraege": eintraege, "mehr": mehr });
            if p.art == art::GRUPPE {
                a["epoche"] = json!(ordnung::epoche(&conn, &p.schluessel)?);
                a["zugestellt_bis"] = json!(zugestellt_bis(&conn, &p)?);
            }
            drop(conn);
            push::merken(z, s.geraet, &p)?;
            v.abos.insert(p);
            Ok(a)
        }
        "quittieren" => {
            let (p, leser, fenster) = leser_postfach(z, &s, b)?;
            let leser = leser.ok_or(Fehler::Ungueltig("leser"))?;
            let bis = b.bis.ok_or(Fehler::Ungueltig("bis"))?;
            let geloescht = quittieren(&mut z.db(), &p, &leser, bis, fenster, heute)?;
            // Group items gone after all acks: tell subscribers (the sender's „zugestellt“).
            if geloescht > 0 && p.art == art::GRUPPE {
                let _ = z.neu.send(p);
            }
            Ok(json!({ "geloescht": geloescht }))
        }
        _ => Err(Fehler::Ungueltig("typ")),
    }
}

/// A known group reader also sees late items of earlier epochs it already read in (in-flight
/// messages encrypted before a commit); a reader that is new with a later token does not.
fn fenster_mit_lesemarke(
    conn: &Connection,
    p: &Postfach,
    leser: Option<&[u8]>,
    fenster: Option<Fenster>,
) -> Result<Option<Fenster>, Fehler> {
    let (Some(f), Some(leser)) = (fenster, leser) else {
        return Ok(fenster);
    };
    let von: Option<i64> = conn
        .query_row(
            "SELECT von_epoche FROM lesemarken WHERE art = ?1 AND postfach = ?2 AND leser = ?3",
            params![p.art, p.schluessel, leser],
            |r| r.get(0),
        )
        .optional()?;
    Ok(Some(Fenster {
        von: von.map_or(f.von, |v| v.min(f.von)),
        bis: f.bis,
    }))
}

/// Mailbox, reader id and (group) token window of a fetch or ack.
type Lesezugriff = (Postfach, Option<Vec<u8>>, Option<Fenster>);

/// Resolves the mailbox and reader for `abholen` / `quittieren`.
fn leser_postfach(z: &Zustand, s: &Sitzung, b: &Befehl) -> Result<Lesezugriff, Fehler> {
    let geraet_leser = s.geraet.to_be_bytes().to_vec();
    match feld(&b.ziel, "ziel")? {
        "gruppe" => {
            let postfach: [u8; 32] = aus_b64_fest(feld(&b.postfach, "postfach")?)?;
            let token = aus_b64(feld(&b.token, "token")?)?;
            let fenster = ordnung::token_pruefen(&z.db(), &postfach, &token)?;
            let leser = b.leser.as_deref().map(aus_b64).transpose()?;
            if leser
                .as_ref()
                .is_some_and(|l| !(16..=32).contains(&l.len()))
            {
                return Err(Fehler::Ungueltig("leser"));
            }
            Ok((
                Postfach {
                    art: art::GRUPPE,
                    schluessel: postfach.to_vec(),
                },
                leser,
                Some(fenster),
            ))
        }
        "geraet" => {
            let token = aus_b64(feld(&b.token, "token")?)?;
            let adresse = hash(&token);
            let eigen: bool = z.db().query_row(
                "SELECT EXISTS(SELECT 1 FROM geraete_postfaecher WHERE token_hash = ?1 AND geraet = ?2)",
                params![adresse, s.geraet],
                |r| r.get(0),
            )?;
            if !eigen {
                return Err(Fehler::NichtGefunden);
            }
            Ok((
                Postfach {
                    art: art::GERAET,
                    schluessel: adresse.to_vec(),
                },
                Some(geraet_leser),
                None,
            ))
        }
        "anfrage" => Ok((
            Postfach {
                art: art::ANFRAGE,
                schluessel: s.konto.to_be_bytes().to_vec(),
            },
            Some(geraet_leser),
            None,
        )),
        _ => Err(Fehler::Ungueltig("ziel")),
    }
}

fn einwerfen(z: &Zustand, s: &Sitzung, b: &Befehl, heute: i64) -> Result<Value, Fehler> {
    let daten = aus_b64(feld(&b.daten, "daten")?)?;
    if daten.is_empty() {
        return Err(Fehler::Ungueltig("daten"));
    }
    let commit = b.commit.unwrap_or(false);
    let ziel = feld(&b.ziel, "ziel")?;
    let max = if ziel == "gruppe" && !commit {
        MAX_ANWENDUNG
    } else {
        MAX_STEUERUNG
    };
    if daten.len() > max {
        return Err(Fehler::ZuGross);
    }
    let (postfach, antwort) = match ziel {
        "gruppe" => {
            let postfach: [u8; 32] = aus_b64_fest(feld(&b.postfach, "postfach")?)?;
            let token = aus_b64(feld(&b.token, "token")?)?;
            let neuer_token = b.neuer_token.as_deref().map(aus_b64).transpose()?;
            let a = ordnung::einwerfen(
                &mut z.db(),
                &Einwurf {
                    postfach: &postfach,
                    token: &token,
                    epoche: b.epoche.ok_or(Fehler::Ungueltig("epoche"))?,
                    commit,
                    neuer_token: neuer_token.as_deref(),
                    erwartet: b.erwartet.ok_or(Fehler::Ungueltig("erwartet"))?,
                    daten: &daten,
                },
                heute,
            )?;
            let p = Postfach {
                art: art::GRUPPE,
                schluessel: postfach.to_vec(),
            };
            (p, json!({ "seq": a.seq, "epoche": a.epoche }))
        }
        "geraet" => {
            let adresse: [u8; 32] = aus_b64_fest(feld(&b.postfach, "postfach")?)?;
            let seq = geraet_einwerfen(&mut z.db(), &adresse, &daten, heute)?;
            let p = Postfach {
                art: art::GERAET,
                schluessel: adresse.to_vec(),
            };
            (p, json!({ "seq": seq }))
        }
        "anfrage" => {
            let (konto, seq) =
                anfrage_einwerfen(&mut z.db(), feld(&b.name, "name")?, &daten, heute)?;
            let p = Postfach {
                art: art::ANFRAGE,
                schluessel: konto.to_be_bytes().to_vec(),
            };
            (p, json!({ "seq": seq }))
        }
        _ => return Err(Fehler::Ungueltig("ziel")),
    };
    push::wecken(z, &postfach, s.geraet);
    // No receivers is fine (nobody subscribed right now).
    let _ = z.neu.send(postfach);
    Ok(antwort)
}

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
