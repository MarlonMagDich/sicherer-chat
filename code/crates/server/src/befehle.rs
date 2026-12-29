//! Relay commands (split from `relais.rs`, BA-13 T08): dispatch of one request frame,
//! mailbox resolution for fetch/ack and deposits. Protocol: see `relais.rs`.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::begrenzung::grenze;
use crate::db::art;
use crate::konto::Sitzung;
use crate::konto::name_gueltig;
use crate::ordnung::{self, Einwurf, Fenster};
use crate::postfaecher::{
    abholen, anfrage_einwerfen, cursor, geraet_einwerfen, quittieren, zugestellt_bis,
};
use crate::relais::{
    Fluechtig, MAX_ANFRAGE, MAX_ANWENDUNG, MAX_STEUERUNG, MAX_TIPPT, MAX_WS_GERAET, Postfach,
    Verbindung,
};
use crate::{Fehler, Zustand, aus_b64, aus_b64_fest, b64, hash, kontingent, push};

/// Request frame (flat; fields are checked per `typ` / `ziel`).
#[derive(Deserialize, Default)]
pub(crate) struct Befehl {
    pub(crate) id: Option<Value>,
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
    /// `abholen`: the fetching device muted this chat – no push wake-ups for it (BA-30, AU-30).
    stumm: Option<bool>,
    /// `einwerfen`: nothing the recipient would see as a new message (receipt, setting, …) –
    /// no push (FE-09).
    still: Option<bool>,
}

fn feld<'a>(wert: &'a Option<String>, name: &'static str) -> Result<&'a str, Fehler> {
    wert.as_deref().ok_or(Fehler::Ungueltig(name))
}

pub(crate) fn ausfuehren(z: &Zustand, v: &mut Verbindung, b: &Befehl) -> Result<Value, Fehler> {
    if b.typ == "anmelden" {
        let token = feld(&b.sitzung, "sitzung")?;
        let s = Sitzung::pruefen(z, token)?;
        v.anwesend = None;
        // PB-07: a device cannot hold an unbounded number of connections.
        if z.push.online_anzahl(s.geraet) >= MAX_WS_GERAET {
            v.sitzung = None;
            return Err(Fehler::ZuViele);
        }
        v.sitzung = Some(token.to_string());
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
            z.begrenzer.zaehlen(
                s.konto_schluessel("gruppe_anlegen"),
                grenze::GRUPPE_ANLEGEN,
                z.jetzt(),
            )?;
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
                ordnung::aktiv(&conn, &p.schluessel, heute)?;
                a["epoche"] = json!(ordnung::epoche(&conn, &p.schluessel)?);
                a["zugestellt_bis"] = json!(zugestellt_bis(&conn, &p)?);
            }
            drop(conn);
            push::merken(z, s.geraet, &p, b.stumm.unwrap_or(false))?;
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
                let _ = z.neu.send(p.clone());
            }
            let mut a = json!({ "geloescht": geloescht });
            if p.art == art::GRUPPE {
                // BA-33 R4: the ack itself can complete delivery (the reader's own device is
                // the last one), so the reader learns it without another fetch.
                a["zugestellt_bis"] = json!(zugestellt_bis(&z.db(), &p)?);
            }
            Ok(a)
        }
        "tippt" => tippt(z, &s, v, b),
        _ => Err(Fehler::Ungueltig("typ")),
    }
}

/// Ephemeral typing signal (AE-23): token check and rate limit, then only the in-memory
/// broadcast to the mailbox's online subscribers – no database write, no push, no log.
fn tippt(z: &Zustand, s: &Sitzung, v: &Verbindung, b: &Befehl) -> Result<Value, Fehler> {
    if feld(&b.ziel, "ziel")? != "gruppe" {
        return Err(Fehler::Ungueltig("ziel"));
    }
    let postfach: [u8; 32] = aus_b64_fest(feld(&b.postfach, "postfach")?)?;
    let token = aus_b64(feld(&b.token, "token")?)?;
    let daten = feld(&b.daten, "daten")?;
    if aus_b64(daten)?.len() > MAX_TIPPT {
        return Err(Fehler::ZuGross);
    }
    ordnung::token_pruefen(&z.db(), &postfach, &token)?;
    // Counter key per device and mailbox; the mailbox id only hashed (memory only anyway).
    let kennung = b64(&hash(&postfach)[..12]);
    z.begrenzer.zaehlen(
        s.schluessel(&format!("tippt:{kennung}")),
        grenze::TIPPT,
        z.jetzt(),
    )?;
    let _ = z.fluechtig.send(Fluechtig {
        postfach: Postfach {
            art: art::GRUPPE,
            schluessel: postfach.to_vec(),
        },
        daten: daten.into(),
        von: v.nummer,
    });
    Ok(json!({}))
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
    let max = match ziel {
        "gruppe" if !commit => MAX_ANWENDUNG,
        "anfrage" => MAX_ANFRAGE,
        _ => MAX_STEUERUNG,
    };
    if daten.len() > max {
        return Err(Fehler::ZuGross);
    }
    kontingent::platz_pruefen(z)?;
    kontingent::einwurf(z, s, daten.len())?;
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
            // Per sender and target inbox (PB-06, PB2-02: never shared by all senders, so one
            // account cannot block a victim's inbox), counted for unknown addresses too.
            z.begrenzer.zaehlen(
                s.konto_schluessel(&format!("postfach:{}:einwurf", b64(&adresse))),
                grenze::GERAET_ZIEL,
                z.jetzt(),
            )?;
            let seq = geraet_einwerfen(&mut z.db(), &adresse, &daten, heute)?;
            let p = Postfach {
                art: art::GERAET,
                schluessel: adresse.to_vec(),
            };
            (p, json!({ "seq": seq }))
        }
        "anfrage" => {
            // Per sending account (PB-02): deposits by name must not probe names at the
            // relay's high deposit rate.
            z.begrenzer
                .zaehlen(s.konto_schluessel("anfrage"), grenze::ANFRAGE, z.jetzt())?;
            let name = feld(&b.name, "name")?;
            if !name_gueltig(name) {
                return Err(Fehler::NichtGefunden);
            }
            // Per sender and target account (PB-06, PB2-02), counted whether it exists or not
            // (no oracle).
            z.begrenzer.zaehlen(
                s.konto_schluessel(&format!("name:{name}:anfrage")),
                grenze::ANFRAGE_ZIEL,
                z.jetzt(),
            )?;
            let (konto, seq) = anfrage_einwerfen(&mut z.db(), name, &daten, heute)?;
            let p = Postfach {
                art: art::ANFRAGE,
                schluessel: konto.to_be_bytes().to_vec(),
            };
            (p, json!({ "seq": seq }))
        }
        _ => return Err(Fehler::Ungueltig("ziel")),
    };
    // Commits (key updates, membership) never show a new message; this also covers clients
    // without `still`. New members are woken by the Welcome in their device inbox.
    if !commit && !b.still.unwrap_or(false) {
        push::wecken(z, &postfach, s);
    }
    // No receivers is fine (nobody subscribed right now).
    let _ = z.neu.send(postfach);
    Ok(antwort)
}
