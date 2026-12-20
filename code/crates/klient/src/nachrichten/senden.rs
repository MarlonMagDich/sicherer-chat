//! Send side of messaging (port of `web/src/lib/senden.ts`; R-05, R-10): offline queue,
//! deposit with epoch retry, Update policy. Content → MLS encrypt + pad in the kern
//! (PrivateMessage, aad = version) → `einwerfen` into the group mailbox with the current token,
//! no sender identity.

use serde_json::{Value, json};

use super::empfangen::{abholen_jetzt, commit_bestaetigt, welcomes_senden};
use super::epochen::{Commitausgang, update_erfolgt, update_faellig};
use super::inhalt::{
    Chat, Chatregel, Inhalt, MAX_EIGENE_SEQS, MAX_TEXT, Nachricht, OffenerCommit, Umschlagziel,
    Zustellung, neue_id, regel_uebernehmen, regelzeit_gueltig,
};
use super::teilnahme::{self, Teilnahme};
use super::{Lauf, chat_laden, chat_sichern};
use crate::api::{aus_b64, b64};
use crate::dateien::Dateiinfo;
use crate::fehler::{Ergebnis, KlientFehler};
use crate::selbstloeschen::{Regel, regel_gueltig};
use crate::{abgleich, konto};

/// What a commit creator returns: the kern's commit and Welcome envelopes for after the ack.
pub type Erzeugt = (kern::gruppe::Ausgang, Vec<Umschlagziel>);

/// Checks and trims a message text (German errors).
pub fn text_pruefen(text: &str, leer_erlaubt: bool) -> Ergebnis<String> {
    let t = text.trim_end().to_owned();
    if !leer_erlaubt && t.trim().is_empty() {
        return Err(KlientFehler::eingabe("Die Nachricht ist leer."));
    }
    if t.encode_utf16().count() > MAX_TEXT {
        return Err(KlientFehler::eingabe(&format!(
            "Höchstens {MAX_TEXT} Zeichen."
        )));
    }
    Ok(t)
}

/// Queues an own message (text or file) in its chat; the caller sends with [`ausgang`].
pub fn einreihen(
    l: &mut Lauf<'_>,
    gruppe: &str,
    text: String,
    datei: Option<Dateiinfo>,
    einmal: bool,
) -> Ergebnis<Nachricht> {
    teilnahme::teilnahme(l.e, gruppe)?;
    let mut c = chat_laden(l, gruppe)?;
    let jetzt = l.jetzt();
    let n = Nachricht {
        id: neue_id()?,
        eigen: true,
        text,
        zeit: jetzt,
        empfangen: jetzt,
        angesehen: Some(jetzt),
        zustand: Some(Zustellung::WirdGesendet),
        seq: None,
        absender: None,
        absender_identitaet: None,
        datei,
        quittiert: false,
        einmal: einmal.then(Default::default),
        unbekannt: false,
        system: false,
        fehler: false,
    };
    c.nachrichten.push(n.clone());
    c.aktivitaet = jetzt;
    chat_sichern(l, &c)?;
    Ok(n)
}

/// Sets the self-destruct rule of a chat for both sides (`None` = defaults again): applied
/// locally at once and sent as an encrypted control message.
pub fn regel_einreihen(l: &mut Lauf<'_>, gruppe: &str, regel: Option<Regel>) -> Ergebnis<()> {
    if regel.as_ref().is_some_and(|r| !regel_gueltig(r)) {
        return Err(KlientFehler::eingabe(
            "Diese Einstellung ist nicht erlaubt.",
        ));
    }
    teilnahme::teilnahme(l.e, gruppe)?;
    let mut c = chat_laden(l, gruppe)?;
    let jetzt = l.jetzt();
    // Later than the rule in force, even with a lagging clock: the newest choice wins.
    let alt = c
        .regel
        .as_ref()
        .filter(|r| regelzeit_gueltig(r.zeit, jetzt))
        .map_or(0, |r| r.zeit + 1);
    let i = Inhalt::Regel {
        id: neue_id()?,
        zeit: jetzt.max(alt),
        regel,
    };
    if let Inhalt::Regel { id, zeit, regel } = &i {
        regel_uebernehmen(
            &mut c,
            Chatregel {
                regel: *regel,
                zeit: *zeit,
                id: id.clone(),
            },
            jetzt,
        );
    }
    c.steuer_ausgang.push(i.json());
    chat_sichern(l, &c)
}

/// An own message still to send (not given up, AE-23).
fn wartet(n: &Nachricht) -> bool {
    n.zustand == Some(Zustellung::WirdGesendet) && !n.fehler
}

/// Whether a send error is permanent (the message gets `Sendestatus::Fehler`); network trouble,
/// rate limits and epoch races are retried.
fn endgueltig(f: &KlientFehler) -> bool {
    matches!(f.code(), Some("nicht_gefunden" | "zu_gross"))
}

/// Marks every waiting message of a chat that can no longer send as failed.
fn wartende_aufgeben(l: &mut Lauf<'_>, c: &mut Chat) {
    let mut geaendert = false;
    for n in c.nachrichten.iter_mut().filter(|n| wartet(n)) {
        n.fehler = true;
        geaendert = true;
    }
    if geaendert {
        l.geaendert.insert(c.gruppe.clone());
    }
}

/// Queues a failed own message again („Erneut senden“).
pub fn erneut(l: &mut Lauf<'_>, gruppe: &str, id: &str) -> Ergebnis<()> {
    teilnahme::teilnahme(l.e, gruppe)?;
    let mut c = chat_laden(l, gruppe)?;
    let n = c
        .nachrichten
        .iter_mut()
        .find(|n| n.id == id && n.eigen && n.fehler)
        .ok_or_else(|| KlientFehler::eingabe("Diese Nachricht gibt es nicht mehr."))?;
    n.fehler = false;
    l.geaendert.insert(c.gruppe.clone());
    chat_sichern(l, &c)
}

/// Queues a control message (e.g. „geöffnet“) in a chat.
pub fn steuer_einreihen(l: &mut Lauf<'_>, gruppe: &str, i: &Inhalt) -> Ergebnis<()> {
    let mut c = chat_laden(l, gruppe)?;
    c.steuer_ausgang.push(i.json());
    chat_sichern(l, &c)
}

/// Sends the queued own messages of a chat in order (offline queue). On failure the queue
/// stays („wird gesendet“) and is retried by the background loop and on every sync.
pub async fn ausgang(l: &mut Lauf<'_>, gruppe: &str) -> Ergebnis<()> {
    let mut c = chat_laden(l, gruppe)?;
    let r = ausgang_jetzt(l, &mut c).await;
    chat_sichern(l, &c)?;
    r
}

/// Whether the chat has anything to send.
pub fn hat_ausgang(l: &Lauf<'_>, c: &Chat, t: &Teilnahme) -> Ergebnis<bool> {
    Ok(!c.welcome_ausgang.is_empty()
        || !c.steuer_ausgang.is_empty()
        || c.nachrichten.iter().any(wartet)
        || (t.ist_konto() && !abgleich::stand_lesen(&l.e.tresor)?.ausgang.is_empty()))
}

pub async fn ausgang_jetzt(l: &mut Lauf<'_>, c: &mut Chat) -> Ergebnis<()> {
    welcomes_senden(l, c).await?;
    let t = teilnahme::teilnahme(l.e, &c.gruppe)?;
    if c.beendet || c.gestoert {
        wartende_aufgeben(l, c);
        return Ok(());
    }
    if !hat_ausgang(l, c, &t)? {
        return Ok(());
    }
    // Process everything pending first, so we encrypt in the newest epoch; a commit with an
    // unknown outcome must be settled before new messages can be encrypted.
    if c.offener_commit.is_some() && pflegen_jetzt(l, c).await? == Commitausgang::Offen {
        return Err(KlientFehler::netzwerk());
    }
    abholen_jetzt(l, c).await?;
    if c.gestoert || c.beendet {
        wartende_aufgeben(l, c);
        return Ok(());
    }
    while let Some(i) = c.steuer_ausgang.first().cloned() {
        let t = teilnahme::teilnahme(l.e, &c.gruppe)?;
        if t.pausiert {
            return Ok(());
        }
        einwerfen_inhalt(l, c, &i).await?;
        c.steuer_ausgang.remove(0);
        chat_sichern(l, c)?;
    }
    if t.ist_konto() {
        // Sync messages wait in the `abgleich` record (written while other chats are open).
        loop {
            let s = abgleich::stand_lesen(&l.e.tresor)?;
            let Some(i) = s.ausgang.first().cloned() else {
                break;
            };
            einwerfen_inhalt(l, c, &i).await?;
            let mut s = abgleich::stand_lesen(&l.e.tresor)?;
            if s.ausgang.first() == Some(&i) {
                s.ausgang.remove(0);
            }
            abgleich::stand_schreiben(&l.e.tresor, &s)?;
        }
    }
    while let Some(pos) = c.nachrichten.iter().position(wartet) {
        let t = teilnahme::teilnahme(l.e, &c.gruppe)?;
        if t.pausiert {
            return Ok(());
        }
        let n = &c.nachrichten[pos];
        let i = match &n.datei {
            Some(d) => Inhalt::Datei {
                id: n.id.clone(),
                zeit: n.zeit,
                text: n.text.clone(),
                datei: d.clone(),
                einmal: n.einmal.is_some(),
            },
            None => Inhalt::Text {
                id: n.id.clone(),
                zeit: n.zeit,
                text: n.text.clone(),
                einmal: n.einmal.is_some(),
            },
        };
        let (id, einmal) = (n.id.clone(), n.einmal.is_some());
        let seq = match einwerfen_inhalt(l, c, &i.json()).await {
            Ok(seq) => seq,
            Err(f) if c.beendet => {
                wartende_aufgeben(l, c);
                chat_sichern(l, c)?;
                return Err(f);
            }
            Err(f) if endgueltig(&f) => {
                if let Some(n) = c.nachrichten.iter_mut().find(|n| n.id == id) {
                    n.fehler = true;
                }
                l.geaendert.insert(c.gruppe.clone());
                chat_sichern(l, c)?;
                continue;
            }
            Err(f) => return Err(f),
        };
        l.geaendert.insert(c.gruppe.clone());
        if let Some(n) = c.nachrichten.iter_mut().find(|n| n.id == id) {
            n.zustand = Some(Zustellung::Gesendet);
            n.seq = Some(seq);
            if einmal {
                // AE-04: the sender keeps no readable copy once it is out.
                crate::einmal::inhalt_entfernen(n);
            }
        }
        if einmal {
            crate::einmal::datei_cache_entfernen(l, &c.gruppe, &id)?;
        }
        chat_sichern(l, c)?;
    }
    // Update policy (7 days / 100 own messages); failures are retried on the next occasion.
    if update_faellig(&c.update, l.jetzt()) {
        let _ = pflegen_jetzt(l, c).await;
    }
    Ok(())
}

/// Encrypt → deposit; returns the seq. `epoche_veraltet`: process commits, encrypt again.
async fn einwerfen_inhalt(l: &mut Lauf<'_>, c: &mut Chat, inhalt: &Value) -> Ergebnis<u64> {
    let g = aus_b64(&c.gruppe)?;
    let klartext = inhalt.to_string().into_bytes();
    let mut versuch = 0;
    loop {
        let t = teilnahme::teilnahme(l.e, &c.gruppe)?;
        let daten = l.e.kern.senden(&g, &klartext)?;
        let epoche = l.e.kern.epoche(&g)?;
        let erwartet = l.e.kern.mitglieder(&g)?.len();
        konto::speichern(l.e)?;
        let mut a = t.ziel();
        a["epoche"] = json!(epoche);
        a["commit"] = json!(false);
        a["erwartet"] = json!(erwartet);
        a["daten"] = json!(b64(&daten));
        match l.relais.anfrage(l.api, l.e, "einwerfen", a).await {
            Ok(a) => {
                let seq = a
                    .get("seq")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| KlientFehler::server("intern"))?;
                c.eigene_seqs.push(seq);
                let n = c.eigene_seqs.len();
                if n > MAX_EIGENE_SEQS {
                    c.eigene_seqs.drain(..n - MAX_EIGENE_SEQS);
                }
                c.update.nachrichten += 1;
                return Ok(seq);
            }
            Err(f) if f.code() == Some("nicht_gefunden") => {
                c.beendet = true;
                chat_sichern(l, c)?;
                return Err(f);
            }
            Err(f) if f.code() == Some("epoche_veraltet") && versuch < 3 => {
                versuch += 1;
                abholen_jetzt(l, c).await?;
            }
            Err(f) => return Err(f),
        }
    }
}

/// Sends an Update commit if the policy says so (or resolves a pending one).
pub async fn pflegen(l: &mut Lauf<'_>, gruppe: &str) -> Ergebnis<Commitausgang> {
    let mut c = chat_laden(l, gruppe)?;
    let r = pflegen_jetzt(l, &mut c).await;
    chat_sichern(l, &c)?;
    r
}

pub async fn pflegen_jetzt(l: &mut Lauf<'_>, c: &mut Chat) -> Ergebnis<Commitausgang> {
    if c.beendet || c.gestoert || teilnahme::teilnahme(l.e, &c.gruppe)?.pausiert {
        return Ok(Commitausgang::NichtFaellig);
    }
    // Catch up first: commits of others, or our own pending commit coming back.
    abholen_jetzt(l, c).await?;
    if c.beendet || c.gestoert {
        return Ok(Commitausgang::NichtFaellig);
    }
    if c.offener_commit.is_none() && !update_faellig(&c.update, l.jetzt()) {
        return Ok(Commitausgang::NichtFaellig);
    }
    let g = aus_b64(&c.gruppe)?;
    commit_jetzt(
        l,
        c,
        Some(move |e: &mut crate::sperre::Entsperrt| {
            Ok(Some((e.kern.aktualisieren(&g)?, Vec::new())))
        }),
    )
    .await
}

/// Deposits the pending own commit, or first creates one with `erzeugen` (none pending;
/// `Ok(None)` = nothing to commit). The caller has caught up with the mailbox. Welcome
/// envelopes travel in the pending commit and are sent only after the ack.
pub async fn commit_jetzt<F>(
    l: &mut Lauf<'_>,
    c: &mut Chat,
    erzeugen: Option<F>,
) -> Ergebnis<Commitausgang>
where
    F: FnOnce(&mut crate::sperre::Entsperrt) -> Ergebnis<Option<Erzeugt>> + Send,
{
    if c.gestoert {
        return Err(KlientFehler::eingabe("Dieser Chat ist gestört."));
    }
    if c.offener_commit.is_none() {
        let Some(f) = erzeugen else {
            return Ok(Commitausgang::NichtFaellig);
        };
        let Some((a, umschlaege)) = f(l.e)? else {
            return Ok(Commitausgang::NichtFaellig);
        };
        c.offener_commit = Some(OffenerCommit {
            daten: b64(&a.commit),
            epoche: a.epoche,
            neuer_token: b64(a.neuer_token.as_ref()),
            umschlaege,
        });
        konto::speichern(l.e)?;
        chat_sichern(l, c)?;
    }
    let o = c.offener_commit.clone().expect("offen");
    let t = teilnahme::teilnahme(l.e, &c.gruppe)?;
    let g = aus_b64(&c.gruppe)?;
    let erwartet = l.e.kern.mitglieder(&g)?.len();
    let mut a = t.ziel();
    a["epoche"] = json!(o.epoche);
    a["commit"] = json!(true);
    a["erwartet"] = json!(erwartet);
    a["neuer_token"] = json!(o.neuer_token);
    a["daten"] = json!(o.daten);
    match l.relais.anfrage(l.api, l.e, "einwerfen", a).await {
        Ok(_) => {}
        Err(f) if f.code() == Some("epoche_veraltet") => {
            // Lost the race: drop ours, process the winner, try again later.
            l.e.kern.verworfen(&g)?;
            c.offener_commit = None;
            konto::speichern(l.e)?;
            chat_sichern(l, c)?;
            abholen_jetzt(l, c).await?;
            return Ok(Commitausgang::Verloren);
        }
        Err(f) if f.code() == Some("nicht_gefunden") => {
            c.beendet = true;
            chat_sichern(l, c)?;
            return Ok(Commitausgang::NichtFaellig);
        }
        // Unknown outcome: keep it pending (resolved on the next fetch or deposited again).
        Err(_) => return Ok(Commitausgang::Offen),
    }
    // Accepted. Read on with the old token up to our own commit: the fetch confirms it (as
    // after a lost answer) and our ack counts for the epoch it closes.
    if abholen_jetzt(l, c).await.is_err() {
        return Ok(Commitausgang::Offen);
    }
    if c.offener_commit
        .as_ref()
        .is_some_and(|x| x.daten == o.daten)
    {
        commit_bestaetigt(l, c).await?;
    }
    chat_sichern(l, c)?;
    Ok(Commitausgang::Bestaetigt)
}

/// A fresh chat's update counter.
pub fn neuer_zaehler(jetzt: u64) -> super::inhalt::Updatezaehler {
    update_erfolgt(jetzt)
}
