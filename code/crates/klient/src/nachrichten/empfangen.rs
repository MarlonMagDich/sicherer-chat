//! Receive side of messaging (port of `web/src/lib/empfangen.ts`, plus the group hook of
//! `gruppen.ts` `abholenJetzt`). `abholen` from the reader cursor (per-group random `leser` id) →
//! MLS decrypt → the sender leaf must be one of the contact's known devices (same account
//! identity and leaf key) or one of this account's own devices; anything else is dropped →
//! store → `quittieren`. The kern state is saved before an ack, so an acked item is never lost.

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use super::inhalt::{Chat, Chatregel, Einmal, Inhalt, Nachricht, Zustellung, regel_uebernehmen};
use super::teilnahme::{self, Partner, Teilnahme};
use super::{
    Lauf, chat_laden, chat_sichern, gruppenzeilen, kern_und_chat_sichern, oder_zurueck, steuerung,
};
use crate::api::{aus_b64, b64};
use crate::fehler::Ergebnis;
use crate::gruppen::liste::{self, gruppenname_sauber, mitglieder_gruppieren};
use crate::kontakte::Gruppenpostfach;
use crate::{abgleich, einmal, konto, kontogruppe, schluesselwechsel};

/// Sender of a group message: credential username and account identity (base64url).
pub struct Absender {
    pub name: String,
    pub identitaet: String,
}

/// Fetches and processes everything new in a chat's group mailbox, then (groups) commits stored
/// proposals of others or repeats the own leave.
pub fn abholen_jetzt<'b>(l: &'b mut Lauf<'_>, c: &'b mut Chat) -> BoxFuture<'b, Ergebnis<()>> {
    async move {
        abholen_basis(l, c).await?;
        crate::gruppen::nach_abholen(l, c).await
    }
    .boxed()
}

/// An ephemeral relay signal (`tippt`, AE-23) for chat `c`: decrypt, check the sender like a
/// mailbox item, accept only `tippt`. A failure (other epoch, replay) is dropped silently and
/// never marks the chat disturbed.
pub fn fluechtig_verarbeiten(l: &mut Lauf<'_>, c: &mut Chat, daten: &[u8]) -> Ergebnis<()> {
    if c.beendet || c.gestoert || !kern::nachricht::ist_anwendung(daten) {
        return Ok(());
    }
    verarbeiten(l, c, daten, false, None, true)?;
    konto::speichern(l.e)
}

async fn abholen_basis(l: &mut Lauf<'_>, c: &mut Chat) -> Ergebnis<()> {
    loop {
        if c.beendet {
            return Ok(());
        }
        let anfrage = abholen_anfrage(l, c)?;
        let a = match l.relais.anfrage(l.api, l.e, "abholen", anfrage).await {
            Ok(a) => a,
            Err(f) if f.code() == Some("nicht_gefunden") => {
                c.beendet = true;
                chat_sichern(l, c)?;
                return Ok(());
            }
            Err(f) => return Err(f),
        };
        let (quittung, mehr) = eintraege_verarbeiten(l, c, &a).await?;
        if let Some(q) = quittung {
            let a = l.relais.anfrage(l.api, l.e, "quittieren", q).await?;
            if zugestellt_uebernehmen(c, &a) {
                chat_sichern(l, c)?;
            }
        }
        if !mehr {
            return Ok(());
        }
    }
}

/// The `abholen` request for chat `c` (token refreshed first).
fn abholen_anfrage(l: &mut Lauf<'_>, c: &Chat) -> Ergebnis<Value> {
    token_auffrischen(l, &c.gruppe)?;
    let t = teilnahme::teilnahme(l.e, &c.gruppe)?;
    let mut anfrage = t.ziel();
    anfrage["leser"] = json!(c.leser);
    // Muted: the server stops waking this device for the chat (BA-30, AU-30).
    if crate::stumm::ist_stumm(l.e, &c.gruppe) {
        anfrage["stumm"] = json!(true);
    }
    Ok(anfrage)
}

/// Applies one `abholen` reply and stores kern state and chat. Returns the `quittieren`
/// request to send afterwards (only once everything read is stored: an acked item is never
/// lost) and whether the server has more. On failure core and chat are as stored.
async fn eintraege_verarbeiten(
    l: &mut Lauf<'_>,
    c: &mut Chat,
    a: &Value,
) -> Ergebnis<(Option<Value>, bool)> {
    let r = eintraege_anwenden(l, c, a).await;
    oder_zurueck(l, c, r)
}

async fn eintraege_anwenden(
    l: &mut Lauf<'_>,
    c: &mut Chat,
    a: &Value,
) -> Ergebnis<(Option<Value>, bool)> {
    l.e.tresor.frei()?;
    // The ack uses the token of the fetch: its epoch window covers exactly the items read.
    let t = teilnahme::teilnahme(l.e, &c.gruppe)?;
    let eintraege = a
        .get("eintraege")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut geaendert = false;
    let mut letzte = None;
    for x in &eintraege {
        let Some(seq) = x.get("seq").and_then(Value::as_u64) else {
            continue;
        };
        letzte = Some(seq);
        if c.eigene_seqs.contains(&seq) {
            geaendert |= gruppenzeilen::eigene_geliefert(c, seq);
            c.reihe.bis = c.reihe.bis.max(seq);
            continue;
        }
        c.reihe.bis = c.reihe.bis.max(seq);
        let daten = x.get("daten").and_then(Value::as_str).unwrap_or("");
        let commit = x.get("commit").and_then(Value::as_bool) == Some(true);
        if commit && c.offener_commit.as_ref().is_some_and(|o| o.daten == daten) {
            // Our own commit whose answer was lost: it won.
            commit_bestaetigt(l, c).await?;
            geaendert = true;
            continue;
        }
        let Ok(d) = aus_b64(daten) else { continue };
        let epoche = x.get("epoche").and_then(Value::as_u64);
        if verarbeiten(l, c, &d, commit, epoche, false)? {
            geaendert = true;
        }
    }
    if zugestellt_uebernehmen(c, a) {
        geaendert = true;
    }
    let Some(bis) = letzte else {
        if geaendert {
            chat_sichern(l, c)?;
        }
        return Ok((None, false));
    };
    // Kern state and chat first, then the ack.
    kern_und_chat_sichern(l, c, None)?;
    let mut q = t.ziel();
    q["leser"] = json!(c.leser);
    q["bis"] = json!(bis);
    let mehr = a.get("mehr").and_then(Value::as_bool) == Some(true);
    Ok((Some(q), mehr))
}

/// Marks own messages up to the reply's `zugestellt_bis` (of `abholen` or `quittieren`) as
/// delivered. True if one changed.
pub fn zugestellt_uebernehmen(c: &mut Chat, a: &Value) -> bool {
    let Some(bis) = a.get("zugestellt_bis").and_then(Value::as_u64) else {
        return false;
    };
    let mut geaendert = false;
    for n in &mut c.nachrichten {
        if n.zustand == Some(Zustellung::Gesendet) && n.seq.is_some_and(|s| s <= bis) {
            n.zustand = Some(Zustellung::Zugestellt);
            geaendert = true;
        }
    }
    geaendert
}

/// Applies the reply of a `quittieren` sent without the lock (BA-33 R4).
pub fn quittung_einbuchen(l: &mut Lauf<'_>, gruppe: &str, a: &Value) -> Ergebnis<()> {
    let mut c = chat_laden(l, gruppe)?;
    if zugestellt_uebernehmen(&mut c, a) {
        chat_sichern(l, &c)?;
    }
    Ok(())
}

/// Fetch without holding the account lock while waiting (BA-33 R4), step 1 under the lock:
/// the `abholen` request for chat `gruppe` (`None`: chat ended). Sending and waiting happen
/// outside the lock.
pub fn abholen_vorbereiten(l: &mut Lauf<'_>, gruppe: &str) -> Ergebnis<Option<Value>> {
    let c = chat_laden(l, gruppe)?;
    if c.beendet {
        return Ok(None);
    }
    abholen_anfrage(l, &c).map(Some)
}

/// Step 2 under the lock: applies the reply. Returns the `quittieren` request (sent by the
/// caller without the lock, after everything read is stored) and whether to fetch again.
pub async fn abholen_einbuchen(
    l: &mut Lauf<'_>,
    gruppe: &str,
    antwort: Ergebnis<Value>,
) -> Ergebnis<(Option<Value>, bool)> {
    let mut c = chat_laden(l, gruppe)?;
    let a = match antwort {
        Ok(a) => a,
        Err(f) if f.code() == Some("nicht_gefunden") => {
            c.beendet = true;
            chat_sichern(l, &c)?;
            return Ok((None, false));
        }
        Err(f) => return Err(f),
    };
    let (q, mehr) = eintraege_verarbeiten(l, &mut c, &a).await?;
    if !mehr {
        crate::gruppen::nach_abholen(l, &mut c).await?;
    }
    chat_sichern(l, &c)?;
    Ok((q, mehr))
}

/// One group item; true if the chat changed. Undecryptable or foreign items are dropped –
/// except a commit the server ordered for an epoch we have not passed yet: the server took its
/// token, so the chat is marked as disturbed (PB-01).
fn verarbeiten(
    l: &mut Lauf<'_>,
    c: &mut Chat,
    daten: &[u8],
    ist_commit: bool,
    epoche: Option<u64>,
    fluechtig: bool,
) -> Ergebnis<bool> {
    use kern::gruppe::Eingang;
    use kern::nachricht::Empfangen;
    let g = aus_b64(&c.gruppe)?;
    let r = match l.e.kern.empfangen(&g, daten, ist_commit) {
        Ok(r) => r,
        Err(_) => {
            // A commit of an epoch already passed is a re-delivery (lost ack), not an attack.
            let vorbei = match epoche {
                Some(ep) => l.e.kern.epoche(&g)? > ep,
                None => false,
            };
            if !ist_commit || c.gestoert || vorbei {
                return Ok(false);
            }
            c.gestoert = true;
            return Ok(true);
        }
    };
    let (daten, absender) = match r {
        Empfangen::Gruppe(Eingang::Vorschlag) => {
            // Group leave: committed by another member after the fetch.
            c.vorschlaege = true;
            return Ok(false);
        }
        Empfangen::Gruppe(Eingang::Commit {
            entfernt, wechsel, ..
        }) => {
            // A foreign commit discards an own pending one (kern) and stored proposals.
            c.offener_commit = None;
            c.vorschlaege = false;
            gruppenzeilen_setzen(l, c, &wechsel)?;
            nach_commit(l, c, entfernt)?;
            if wechsel.durch.identitaet != l.e.kern.identitaet()? {
                anfrage_beantwortet(l, &c.gruppe)?;
            }
            return Ok(true);
        }
        Empfangen::Gruppe(Eingang::Anwendung { .. }) => return Ok(false),
        Empfangen::Nachricht { daten, absender } => (daten, absender),
    };
    let t = teilnahme::teilnahme(l.e, &c.gruppe)?;
    let mitglieder = l.e.kern.mitglieder(&g)?;
    let Some(m) = mitglieder.iter().find(|x| x.index == absender) else {
        return Ok(false);
    };
    let eigen = m.identitaet == l.e.kern.identitaet()?;
    match &t.partner {
        Partner::Kontakt(k) if !eigen => {
            let bekannt = k
                .geraete
                .iter()
                .find(|x| x.id == b64(&m.geraet_id))
                .is_some_and(|x| x.schluessel == b64(&m.geraet_schluessel));
            if b64(&m.identitaet) != k.identitaet || !bekannt {
                return Ok(false);
            }
        }
        // Only own devices are leaves of the Konto-Gruppe.
        Partner::Konto if !eigen => return Ok(false),
        // Groups: every current member may send (the kern checked leaf and co-signature).
        _ => {}
    }
    if !eigen {
        anfrage_beantwortet(l, &c.gruppe)?;
    }
    let Some(inhalt) = Inhalt::lesen(&daten) else {
        return Ok(false);
    };
    // `tippt` only over the ephemeral relay, and nothing else over it (AE-23).
    if fluechtig != matches!(inhalt, Inhalt::Tippt { .. }) {
        return Ok(false);
    }
    let absender = (matches!(t.partner, Partner::Gruppe(_)) && !eigen).then(|| Absender {
        name: m.benutzername.clone(),
        identitaet: b64(&m.identitaet),
    });
    let geraet = b64(&m.geraet_id);
    inhalt_anwenden(l, c, &t, inhalt, eigen, absender, &geraet)
}

fn inhalt_anwenden(
    l: &mut Lauf<'_>,
    c: &mut Chat,
    t: &Teilnahme,
    i: Inhalt,
    eigen: bool,
    absender: Option<Absender>,
    geraet: &str,
) -> Ergebnis<bool> {
    if t.ist_konto() {
        if let Inhalt::Abgleich { eintraege, .. } = i
            && eigen
        {
            kontogruppe::eintraege_anwenden(l, &eintraege, true)?;
        }
        return Ok(false);
    }
    let jetzt = l.jetzt();
    let (id, zeit, text, datei, einmal, unbekannt) = match i {
        Inhalt::Regel { id, zeit, regel } => {
            return Ok(regel_uebernehmen(c, Chatregel { regel, zeit, id }, jetzt));
        }
        // Sync items count only inside the Konto-Gruppe.
        Inhalt::Abgleich { .. } => return Ok(false),
        Inhalt::Geoeffnet { nachricht, .. } => {
            let wer = match (&t.partner, &absender) {
                (_, Some(a)) => a.name.clone(),
                (Partner::Kontakt(k), None) => k.name.clone(),
                _ => String::new(),
            };
            return einmal::quittung_anwenden(l, c, &nachricht, eigen, &wer);
        }
        Inhalt::Loeschen { nachricht, .. } => {
            return steuerung::loeschen_anwenden(l, c, &nachricht, eigen, absender.as_ref());
        }
        Inhalt::Bildschirmfoto {
            id,
            zeit,
            beschreibung,
        } => {
            let wer = steuerung::anzeigename(t, absender.as_ref());
            return steuerung::bildschirmfoto_anwenden(l, c, id, zeit, &beschreibung, eigen, &wer);
        }
        Inhalt::Schutzstatus {
            bildschirmschutz, ..
        } => {
            let wer = steuerung::anzeigename(t, absender.as_ref());
            return Ok(steuerung::schutzstatus_anwenden(
                c,
                geraet,
                &wer,
                bildschirmschutz,
                eigen,
            ));
        }
        Inhalt::Gelesen { bis, an, .. } => {
            return steuerung::gelesen_anwenden(l, c, t, bis, an, eigen, absender.as_ref());
        }
        Inhalt::Tippt { tippt, an, .. } => {
            steuerung::tippt_anwenden(l, c, t, tippt, an, eigen, absender.as_ref());
            return Ok(false);
        }
        Inhalt::Text {
            id,
            zeit,
            text,
            einmal,
        } => (id, zeit, text, None, einmal, false),
        Inhalt::Datei {
            id,
            zeit,
            text,
            datei,
            einmal,
        } => (id, zeit, text, Some(datei), einmal, false),
        Inhalt::Unbekannt { id, zeit } => (id, zeit, String::new(), None, false, true),
    };
    if c.nachrichten.iter().any(|n| n.id == id) {
        return Ok(false);
    }
    let absender_fuer_tippen = absender.as_ref().map(|a| Absender {
        name: a.name.clone(),
        identitaet: a.identitaet.clone(),
    });
    let mut n = Nachricht {
        id,
        eigen,
        text,
        zeit,
        empfangen: jetzt,
        angesehen: eigen.then_some(jetzt),
        zustand: eigen.then_some(Zustellung::Gesendet),
        seq: None,
        absender: absender.as_ref().map(|a| a.name.clone()),
        absender_identitaet: absender.map(|a| a.identitaet),
        datei,
        quittiert: false,
        einmal: einmal.then(Einmal::default),
        unbekannt,
        system: false,
        systemart: Default::default(),
        fehler: false,
        gemeldet: false,
        fruehestens: 0,
    };
    if einmal {
        // The sender side (own other devices too) keeps only the placeholder; a message already
        // opened on another own device (sync item first) arrives as opened.
        let schon = abgleich::stand_lesen(&l.e.tresor)?
            .eintraege
            .get(&einmal::schluessel(&c.gruppe, &n.id))
            .is_some_and(|x| !x.w.is_null());
        if eigen || schon {
            einmal::inhalt_entfernen(&mut n);
            if schon && let Some(e) = n.einmal.as_mut() {
                e.geoeffnet = true;
            }
        }
    }
    if !eigen {
        l.eingegangen.insert(c.gruppe.clone());
        steuerung::tippen_beendet(l, c, t, absender_fuer_tippen.as_ref());
    }
    n.fruehestens = gruppenzeilen::geliefert(c, n.zeit);
    c.nachrichten.push(n);
    c.nachrichten.sort_by_key(|n| n.platz());
    c.aktivitaet = c.aktivitaet.max(jetzt);
    Ok(true)
}

/// The contact of chat `gruppe` sent something: an own request to it was accepted (AE-28).
fn anfrage_beantwortet(l: &mut Lauf<'_>, gruppe: &str) -> Ergebnis<()> {
    if let Some(mut k) = crate::kontakte::zu_gruppe(&l.e.tresor, gruppe)?.filter(|k| k.angefragt) {
        k.angefragt = false;
        crate::kontakte::speichern(&l.e.tresor, k)?;
        l.kontakte_geaendert = true;
    }
    Ok(())
}

/// Group lines of a merged commit (AE-29); 1:1 chats and the Konto-Gruppe have none.
fn gruppenzeilen_setzen(
    l: &mut Lauf<'_>,
    c: &mut Chat,
    w: &kern::gruppe::Kontowechsel,
) -> Ergebnis<()> {
    if matches!(
        teilnahme::teilnahme(l.e, &c.gruppe)?.partner,
        Partner::Gruppe(_)
    ) {
        gruppenzeilen::commit_anwenden(l, c, w)?;
    }
    Ok(())
}

/// Merge after the server's ack; the mailbox token moves to the new epoch.
pub async fn commit_bestaetigt(l: &mut Lauf<'_>, c: &mut Chat) -> Ergebnis<()> {
    let g = aus_b64(&c.gruppe)?;
    let offen = c.offener_commit.take();
    let r = l.e.kern.bestaetigt(&g);
    if let Err(f) = r {
        // The kern has no pending commit (its state and the chat record diverged, PA-02):
        // resync. Already past the commit's epoch → it was merged; else the group moved on.
        let Some(o) = offen else { return Err(f.into()) };
        if l.e.kern.epoche(&g)? <= o.epoche {
            c.gestoert = true;
        } else {
            nach_commit(l, c, false)?;
        }
        return kern_und_chat_sichern(l, c, None);
    }
    gruppenzeilen_setzen(l, c, &r?)?;
    c.update = super::epochen::update_erfolgt(l.jetzt());
    if let Some(o) = offen {
        c.welcome_ausgang.extend(o.umschlaege);
    }
    nach_commit(l, c, false)?;
    kern_und_chat_sichern(l, c, None)?;
    let _ = welcomes_senden(l, c).await;
    Ok(())
}

/// Delivers Welcome envelopes of acked commits to the device inboxes (retried on failure).
pub async fn welcomes_senden(l: &mut Lauf<'_>, c: &mut Chat) -> Ergebnis<()> {
    while let Some(u) = c.welcome_ausgang.first().cloned() {
        l.relais
            .anfrage(
                l.api,
                l.e,
                "einwerfen",
                json!({ "ziel": "geraet", "postfach": u.postfach, "daten": u.daten }),
            )
            .await?;
        c.welcome_ausgang.remove(0);
        chat_sichern(l, c)?;
    }
    Ok(())
}

/// Self-heal: the kern is ahead of the stored token (a merge whose bookkeeping was lost). A
/// replaced token reaches no newer epochs, so the current one is derived again.
fn token_auffrischen(l: &mut Lauf<'_>, gruppe: &str) -> Ergebnis<()> {
    let t = teilnahme::teilnahme(l.e, gruppe)?;
    let g = aus_b64(gruppe)?;
    if l.e.kern.epoche(&g)? <= t.postfach.epoche {
        return Ok(());
    }
    let p = l.e.kern.postfach(&g)?;
    teilnahme::postfach_setzen(
        l.e,
        gruppe,
        Gruppenpostfach {
            id: t.postfach.id,
            token: b64(p.token.as_ref()),
            epoche: p.epoche,
        },
    )
}

/// After a merged commit: new epoch token, key-change check / group refresh, removal.
pub fn nach_commit(l: &mut Lauf<'_>, c: &mut Chat, entfernt: bool) -> Ergebnis<()> {
    if entfernt {
        c.beendet = true;
        return Ok(());
    }
    let g = aus_b64(&c.gruppe)?;
    let p = l.e.kern.postfach(&g)?;
    let t = teilnahme::teilnahme(l.e, &c.gruppe)?;
    let postfach = Gruppenpostfach {
        id: t.postfach.id.clone(),
        token: b64(p.token.as_ref()),
        epoche: p.epoche,
    };
    match t.partner {
        Partner::Gruppe(mut e) => {
            let selbst = l.e.kern.identitaet()?;
            let mitglieder = mitglieder_gruppieren(&l.e.kern.mitglieder(&g)?, &selbst);
            if let Some(n) = gruppenname_sauber(l.e.kern.gruppenname(&g)?.as_deref()) {
                e.name = n;
            }
            e.admin = mitglieder.iter().any(|m| m.eigen && m.admin);
            e.mitglieder = mitglieder;
            e.postfach = postfach;
            liste::speichern(&l.e.tresor, e)?;
            l.kontakte_geaendert = true;
        }
        Partner::Kontakt(mut k) => {
            k.postfach = postfach;
            let vorher = k.zustand;
            let k = crate::kontakte::speichern(&l.e.tresor, k)?;
            if schluesselwechsel::pruefen(l.e, k)?.zustand != vorher {
                l.kontakte_geaendert = true;
            }
        }
        Partner::Konto => teilnahme::postfach_setzen(l.e, &c.gruppe, postfach)?,
    }
    Ok(())
}
