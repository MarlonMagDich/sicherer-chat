//! Messaging facade (port of `web/src/lib/nachrichten.ts`; R-05, R-08, R-10, R-11). Every
//! contact is a 2-member MLS group (all devices of both accounts are leaves); its server mailbox
//! has a fixed random id and a delivery token that rotates with every epoch. Receive side:
//! `empfangen.rs`; send side: `senden.rs`; data model and content format: `inhalt.rs`.
//!
//! Local storage: one encrypted store record `chat:<group id>` per chat (messages, queue,
//! reader id, rule) and `datei:<group id>:<message id>` per cached file.
//!
//! One operation = one [`Lauf`] over the unlocked state (the `Klient` mutex serialises them like
//! the TS `reihe` queue). It collects which chats changed for the UI events and whether the
//! Konto-Gruppe has sync items to send afterwards.

pub mod empfangen;
pub mod epochen;
pub mod gruppenzeilen;
pub mod inhalt;
pub mod senden;
pub mod steuerung;
pub mod teilnahme;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::Value;

use crate::api::{Api, b64};
use crate::fehler::{Ergebnis, KlientFehler};
use crate::gruppen::liste;
use crate::kontakte::{self, Kontakt};
use crate::relais::Relais;
use crate::selbstloeschen::{self, Regel, loeschzeit};
use crate::sperre::Entsperrt;
use crate::tippen::Tippsignal;
use crate::{Klient, beziehung, einmal, geraeteabgleich, kontogruppe};
use gruppenzeilen::Systemart;
use inhalt::{Chat, Nachricht, Zustellung, chat_name, datei_name};

/// One operation on the unlocked state.
pub struct Lauf<'a> {
    pub api: &'a Api,
    pub relais: &'a Relais,
    pub e: &'a mut Entsperrt,
    /// Test clock offset (ms).
    pub versatz: i64,
    /// Chats changed in this run (UI event `chat_geaendert`).
    pub geaendert: BTreeSet<String>,
    /// Contacts, requests or groups changed (UI event `kontakte_geaendert`).
    pub kontakte_geaendert: bool,
    /// Chats with a new message from someone else in this run (notification decision, BA-30).
    pub eingegangen: BTreeSet<String>,
    /// Groups whose stored proposals are being committed (no re-entry from the fetch).
    pub festschreibend: BTreeSet<String>,
    /// Sync items are queued for the Konto-Gruppe.
    pub konto_senden: bool,
    /// A valid remote wipe command arrived (`fernloeschen.rs`).
    pub loeschbefehl: bool,
    /// Typing signals of this run (`None` = clear the chat), memory only (`tippen.rs`).
    pub tippen: Vec<(String, Option<Tippsignal>)>,
}

/// What a run reports to the UI after the state lock is released.
#[derive(Default)]
pub struct Meldungen {
    pub chats: BTreeSet<String>,
    pub kontakte: bool,
    pub loeschbefehl: bool,
    pub tippen: Vec<(String, Option<Tippsignal>)>,
}

impl<'a> Lauf<'a> {
    pub fn neu(api: &'a Api, relais: &'a Relais, e: &'a mut Entsperrt, versatz: i64) -> Self {
        Self {
            api,
            relais,
            e,
            versatz,
            geaendert: BTreeSet::new(),
            kontakte_geaendert: false,
            eingegangen: BTreeSet::new(),
            festschreibend: BTreeSet::new(),
            konto_senden: false,
            loeschbefehl: false,
            tippen: Vec::new(),
        }
    }

    pub fn jetzt(&self) -> u64 {
        beziehung::jetzt_ms().saturating_add_signed(self.versatz)
    }

    /// Sends queued sync items (offline they stay queued) and returns the UI events.
    pub async fn abschliessen(mut self) -> Meldungen {
        if self.konto_senden && !self.loeschbefehl {
            self.konto_senden = false;
            let _ = kontogruppe::ausgang(&mut self).await;
        }
        Meldungen {
            chats: self.geaendert,
            kontakte: self.kontakte_geaendert,
            loeschbefehl: self.loeschbefehl || self.e.fernloeschen,
            tippen: self.tippen,
        }
    }
}

/// The stored chat, or a fresh one (random reader id).
pub fn chat_laden(l: &Lauf<'_>, gruppe: &str) -> Ergebnis<Chat> {
    if let Some(c) = l.e.tresor.lesen_json::<Chat>(&chat_name(gruppe))? {
        return Ok(c);
    }
    let mut leser = [0u8; 16];
    getrandom::fill(&mut leser).map_err(|_| KlientFehler::intern("zufall"))?;
    // A new chat announces this side's „Lesebestätigungen“ setting right away (BA-33 R2/R3);
    // until the other side's announcement arrives, it counts as off here, so neither side
    // sends positions or typing before it knows.
    let ist_konto = teilnahme::finden(l.e, gruppe)?.is_some_and(|t| t.ist_konto());
    let steuer_ausgang = if !ist_konto {
        vec![
            inhalt::Inhalt::Gelesen {
                id: inhalt::neue_id()?,
                zeit: l.jetzt(),
                bis: Vec::new(),
                an: crate::quittungen::eigen_an(l.e, gruppe),
            }
            .json(),
        ]
    } else {
        Vec::new()
    };
    Ok(Chat {
        gruppe: gruppe.to_owned(),
        leser: b64(&leser),
        nachrichten: Vec::new(),
        eigene_seqs: Vec::new(),
        aktivitaet: 0,
        beendet: false,
        update: epochen::update_erfolgt(l.jetzt()),
        offener_commit: None,
        regel: None,
        steuer_ausgang,
        vorschlaege: false,
        welcome_ausgang: Vec::new(),
        gestoert: false,
        ohne_schutz: Default::default(),
        schutz_gesendet: None,
        gelesen_durch: Default::default(),
        quittungen_aus_von: Default::default(),
        quittungen_bekannt: Some(Default::default()),
        tippt_seit_einwurf: 0,
        vorbereitet: None,
        reihe: Default::default(),
    })
}

pub fn chat_sichern(l: &mut Lauf<'_>, c: &Chat) -> Ergebnis<()> {
    l.e.tresor.schreiben_json(&chat_name(&c.gruppe), c)?;
    l.geaendert.insert(c.gruppe.clone());
    Ok(())
}

/// Crypto state and chat (for a new group its entry too) in one transaction: after a crash the
/// store has both or neither, and the server hands out again what was not acked. If the write
/// fails, both are back at their stored state ([`oder_zurueck`]).
pub fn kern_und_chat_sichern(
    l: &mut Lauf<'_>,
    c: &mut Chat,
    neu: Option<&liste::Gruppeneintrag>,
) -> Ergebnis<()> {
    let r = crate::konto::speichern_mit(l.e, |t| {
        if let Some(g) = neu {
            liste::speichern(t, g.clone())?;
        }
        t.schreiben_json(&chat_name(&c.gruppe), c)
    });
    oder_zurueck(l, c, r)?;
    l.geaendert.insert(c.gruppe.clone());
    Ok(())
}

/// After a failure between a change of the crypto state and its save, core and chat in memory
/// go back to what is stored: a later save must not keep a commit without its group line, and
/// the retry applies the item again. Safe for the sender ratchet: nothing encrypted leaves
/// before it is stored. If the stored state cannot be read, nothing is written or processed any
/// more until the next call has restored it (`konto::wiederherstellen`).
pub fn oder_zurueck<R>(l: &mut Lauf<'_>, c: &mut Chat, r: Ergebnis<R>) -> Ergebnis<R> {
    if r.is_err() {
        if let Ok(Some((kern, daten))) = crate::konto::gespeichert(&l.e.tresor)
            && let Ok(chat) = chat_laden(l, &c.gruppe)
        {
            l.e.kern = kern;
            l.e.daten = daten;
            *c = chat;
        } else {
            l.e.tresor.blockieren(true);
        }
    }
    r
}

/// Removes a chat record with its cached files.
pub fn chat_entfernen(l: &mut Lauf<'_>, gruppe: &str) -> Ergebnis<()> {
    if let Some(c) = l.e.tresor.lesen_json::<Chat>(&chat_name(gruppe))? {
        for n in &c.nachrichten {
            l.e.tresor.entfernen(&datei_name(gruppe, &n.id))?;
        }
    }
    l.e.tresor.entfernen(&chat_name(gruppe))?;
    l.geaendert.insert(gruppe.to_owned());
    Ok(())
}

/// Active self-destruct rule of a chat (per-chat setting, else the default).
pub fn regel(e: &Entsperrt, c: &Chat) -> Regel {
    c.regel
        .as_ref()
        .and_then(|r| r.regel)
        .unwrap_or(e.daten.einstellungen.selbstloeschen)
}

/// Deletes expired messages in every chat (R-08) with their cached files; returns how many.
pub fn fegen(l: &mut Lauf<'_>) -> Ergebnis<usize> {
    let jetzt = l.jetzt();
    let mut anzahl = 0;
    for gruppe in teilnahme::alle_chats(l.e)? {
        let Some(mut c) = l.e.tresor.lesen_json::<Chat>(&chat_name(&gruppe))? else {
            continue;
        };
        let r = regel(l.e, &c);
        let (weg, bleiben): (Vec<Nachricht>, Vec<Nachricht>) = c
            .nachrichten
            .into_iter()
            .partition(|n| selbstloeschen::abgelaufen(n.empfangen, n.angesehen, &r, jetzt));
        c.nachrichten = bleiben;
        if weg.is_empty() {
            continue;
        }
        anzahl += weg.len();
        chat_sichern(l, &c)?;
        // The decrypted local copies of their files go with them.
        for n in &weg {
            l.e.tresor.entfernen(&datei_name(&gruppe, &n.id))?;
        }
    }
    Ok(anzahl)
}

// ---- views ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Chatart {
    Kontakt,
    Gruppe,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DateiAnsicht {
    pub name: String,
    pub typ: String,
    pub groesse: u64,
    /// Sender-made thumbnail (data URL), if any.
    pub vorschau: Option<String>,
    /// A decrypted copy is on this device.
    pub lokal: bool,
    /// Voice message length in seconds (AE-21); `None` for images and files.
    pub dauer: Option<u32>,
}

/// Send state of an own message (AE-23).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Sendestatus {
    /// Queued, goes out in the background (retried until it works).
    Sendet,
    Gesendet,
    Gelesen,
    /// Cannot be sent (chat ended or disturbed, refused by the server); `erneut_senden` retries.
    Fehler,
}

/// The explicitly acknowledged own message ids of every required reader (AE-23, BA-33 R3),
/// `None` without one or while this side has read receipts off. An own message is read once
/// every set contains its id, independent of order and clocks. 1:1: the contact; groups: every
/// other member known to have them on (at least one); a member whose setting has not arrived
/// yet counts as off and holds nothing back.
pub fn lesegrenze<'c>(
    e: &Entsperrt,
    c: &'c Chat,
) -> Option<Vec<&'c std::collections::BTreeSet<String>>> {
    if !crate::quittungen::eigen_an(e, &c.gruppe) || c.gelesen_durch.is_empty() {
        return None;
    }
    let t = teilnahme::finden(e, &c.gruppe).ok().flatten()?;
    let leser: Vec<String> = match &t.partner {
        teilnahme::Partner::Kontakt(k) => vec![k.identitaet.clone()],
        teilnahme::Partner::Gruppe(g) => g
            .mitglieder
            .iter()
            .filter(|m| {
                !m.eigen
                    && !c.quittungen_aus_von.contains(&m.identitaet)
                    && match &c.quittungen_bekannt {
                        Some(b) => b.contains(&m.identitaet),
                        // Stored before the field existed: only a receipt proves „on“.
                        None => c.gelesen_durch.contains_key(&m.identitaet),
                    }
            })
            .map(|m| m.identitaet.clone())
            .collect(),
        teilnahme::Partner::Konto => return None,
    };
    if leser.is_empty() {
        return None;
    }
    leser.iter().map(|w| c.gelesen_durch.get(w)).collect()
}

fn sendestatus(n: &Nachricht, gelesen: bool) -> Option<Sendestatus> {
    if !n.eigen || n.system {
        return None;
    }
    Some(match n.zustand {
        _ if n.fehler => Sendestatus::Fehler,
        Some(Zustellung::WirdGesendet) => Sendestatus::Sendet,
        _ if gelesen => Sendestatus::Gelesen,
        _ => Sendestatus::Gesendet,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NachrichtAnsicht {
    pub id: String,
    pub eigen: bool,
    /// Empty for a one-time message (until opened with `einmal_oeffnen`) and placeholders.
    pub text: String,
    /// Sender clock, ms.
    pub zeit_ms: u64,
    pub zustand: Option<Zustellung>,
    /// Own messages (AE-23): `Sendet` (shown at once, pulsing), `Gesendet`, `Gelesen` (read
    /// receipts on for both; groups: read by every member who has them on), `Fehler`.
    pub sendestatus: Option<Sendestatus>,
    /// Group chats: the contact's name for a known account, else the credential username.
    pub absender: Option<String>,
    /// Group chats: the sender's account identity (base64url), as in `MitgliedAnsicht`.
    pub absender_identitaet: Option<String>,
    /// „Gruppenmitglied“ for senders who are not contacts, else empty.
    pub absender_marke: String,
    /// „Anderes Konto als dein Kontakt“ when a non-contact is named like a contact (PC-01).
    pub absender_warnung: Option<String>,
    pub datei: Option<DateiAnsicht>,
    /// One-time message (AE-04): show the placeholder.
    pub einmal: bool,
    /// One-time message already opened (content gone).
    pub geoeffnet: bool,
    /// Own one-time messages: who opened it.
    pub geoeffnet_von: Vec<String>,
    /// Content of a newer app version this core cannot show.
    pub unbekannt: bool,
    /// Time until the message deletes itself (ms).
    pub loescht_in_ms: u64,
    /// System line (`systemart`): show `text` centered, no bubble, no menu.
    pub system: bool,
    /// Kind of a system line, `None` for messages.
    pub systemart: Option<Systemart>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Chatzeile {
    pub gruppe: String,
    pub titel: String,
    pub art: Chatart,
    pub letzte: Option<NachrichtAnsicht>,
    pub ungelesen: u32,
    pub aktivitaet_ms: u64,
    /// Key change not yet acknowledged (R-04) or leaving the group.
    pub pausiert: bool,
    /// Chat ended (contact deleted it, removed from the group).
    pub beendet: bool,
    /// The members cannot follow the server any more (PB-01).
    pub gestoert: bool,
    /// Names of other members (1:1: the contact) with screenshot protection off (AE-20).
    pub ohne_bildschirmschutz: Vec<String>,
}

/// Marker of a member whose username equals a contact's name but whose account differs.
pub const ANDERES_KONTO: &str = "Anderes Konto als dein Kontakt";

pub fn ansicht(
    e: &Entsperrt,
    c: &Chat,
    n: &Nachricht,
    kontakte: &[Kontakt],
    jetzt: u64,
) -> NachrichtAnsicht {
    let gelesen = gelesen_bis(n, lesegrenze(e, c).as_deref());
    ansicht_mit(e, c, n, kontakte, jetzt, gelesen)
}

/// All messages of a chat for the UI (read limit computed once).
pub fn ansichten(
    e: &Entsperrt,
    c: &Chat,
    kontakte: &[Kontakt],
    jetzt: u64,
) -> Vec<NachrichtAnsicht> {
    let grenze = lesegrenze(e, c);
    c.nachrichten
        .iter()
        .map(|n| ansicht_mit(e, c, n, kontakte, jetzt, gelesen_bis(n, grenze.as_deref())))
        .collect()
}

/// Whether every required reader acknowledged own message `n` (see [`lesegrenze`]).
fn gelesen_bis(n: &Nachricht, grenze: Option<&[&std::collections::BTreeSet<String>]>) -> bool {
    n.eigen && !n.system && grenze.is_some_and(|g| g.iter().all(|s| s.contains(&n.id)))
}

fn ansicht_mit(
    e: &Entsperrt,
    c: &Chat,
    n: &Nachricht,
    kontakte: &[Kontakt],
    jetzt: u64,
    gelesen: bool,
) -> NachrichtAnsicht {
    let (mut absender, mut marke, mut warnung) = (n.absender.clone(), String::new(), None);
    if n.absender.is_some() {
        marke = "Gruppenmitglied".into();
        if let Some(id) = &n.absender_identitaet {
            if let Some(k) = kontakte.iter().find(|k| &k.identitaet == id) {
                absender = Some(k.name.clone());
                marke.clear();
            } else if kontakte
                .iter()
                .any(|k| Some(&k.name) == n.absender.as_ref())
            {
                warnung = Some(ANDERES_KONTO.to_owned());
            }
        }
    }
    let einmal = n.einmal.clone().unwrap_or_default();
    let verborgen = n.einmal.is_some() && !einmal.offen;
    NachrichtAnsicht {
        id: n.id.clone(),
        eigen: n.eigen,
        text: if verborgen {
            String::new()
        } else {
            n.text.clone()
        },
        zeit_ms: n.zeit,
        zustand: n.zustand,
        sendestatus: sendestatus(n, gelesen),
        absender,
        absender_identitaet: n.absender_identitaet.clone(),
        absender_marke: marke,
        absender_warnung: warnung,
        datei: n
            .datei
            .as_ref()
            .filter(|_| !verborgen)
            .map(|d| DateiAnsicht {
                name: d.name.clone(),
                typ: d.typ.clone(),
                groesse: d.groesse,
                vorschau: d.vorschau.clone(),
                dauer: d.dauer,
                lokal: e
                    .tresor
                    .namen(&datei_name(&c.gruppe, &n.id))
                    .is_ok_and(|l| !l.is_empty()),
            }),
        einmal: n.einmal.is_some(),
        geoeffnet: einmal.geoeffnet,
        geoeffnet_von: einmal.geoeffnet_von,
        unbekannt: n.unbekannt,
        loescht_in_ms: loeschzeit(n.empfangen, n.angesehen, &regel(e, c)).saturating_sub(jetzt),
        system: n.system,
        systemart: n.system.then_some(n.systemart),
    }
}

/// Chat list: contacts and groups with last message and unread count; newest first.
pub fn uebersicht(l: &Lauf<'_>) -> Ergebnis<Vec<Chatzeile>> {
    let jetzt = l.jetzt();
    let kontakte = kontakte::alle(&l.e.tresor)?;
    let mut zeilen = Vec::new();
    let zeile = |c: Chat, titel: String, art, angelegt: u64, pausiert| Chatzeile {
        letzte: c
            .nachrichten
            .last()
            .map(|n| ansicht(l.e, &c, n, &kontakte, jetzt)),
        ungelesen: c
            .nachrichten
            .iter()
            .filter(|n| !n.eigen && n.angesehen.is_none() && !n.ist_gruppenzeile())
            .count() as u32,
        aktivitaet_ms: c.aktivitaet.max(angelegt),
        beendet: c.beendet,
        gestoert: c.gestoert,
        ohne_bildschirmschutz: steuerung::ohne_schutz_namen(&c),
        gruppe: c.gruppe,
        titel,
        art,
        pausiert,
    };
    for k in &kontakte {
        let c = chat_laden(l, &k.gruppe)?;
        zeilen.push(zeile(
            c,
            k.name.clone(),
            Chatart::Kontakt,
            k.angelegt,
            kontakte::pausiert(k),
        ));
    }
    for g in liste::alle(&l.e.tresor)? {
        let c = chat_laden(l, &g.gruppe)?;
        zeilen.push(zeile(
            c,
            g.name.clone(),
            Chatart::Gruppe,
            g.angelegt,
            g.verlassen.is_some(),
        ));
    }
    zeilen.sort_by(|a, b| {
        b.aktivitaet_ms
            .cmp(&a.aktivitaet_ms)
            .then_with(|| a.titel.cmp(&b.titel))
    });
    Ok(zeilen)
}

/// Fetch, send and maintain every chat, the device inbox and the own-device sync (after unlock,
/// on reconnect, foreground or a push).
pub async fn synchronisieren(l: &mut Lauf<'_>) -> Ergebnis<()> {
    beziehung::eingang_abholen(l).await?;
    if l.loeschbefehl {
        return Ok(());
    }
    for g in teilnahme::alle_chats(l.e)? {
        let mut c = chat_laden(l, &g)?;
        let _ = empfangen::abholen_jetzt(l, &mut c).await;
        // New chats (pairing, new group) and missed changes get the own protection state.
        steuerung::schutz_einreihen(l, &mut c)?;
        let _ = senden::ausgang_jetzt(l, &mut c).await;
        let _ = senden::pflegen_jetzt(l, &mut c).await;
        chat_sichern(l, &c)?;
    }
    let _ = geraeteabgleich::geraete_abgleichen(l, None).await;
    kontogruppe::abgleichen(l)?;
    Ok(())
}

/// Runs `$body` with a [`Lauf`] named `$l` over the unlocked state, then reports its events.
macro_rules! mit_lauf {
    ($k:expr, $l:ident, $body:expr) => {{
        let mut o = $k.offen().await?;
        let versatz = $k.versatz.load(std::sync::atomic::Ordering::Relaxed);
        #[allow(unused_mut)]
        let mut $l = $crate::nachrichten::Lauf::neu(&$k.api, &$k.relais, &mut *o, versatz);
        let r = $body;
        let m = $l.abschliessen().await;
        drop(o);
        $k.melden(m).await;
        r
    }};
}
pub(crate) use mit_lauf;

impl Klient {
    /// Fires the UI events of a finished run (outside the state lock).
    pub(crate) async fn melden(&self, m: Meldungen) {
        if m.loeschbefehl {
            crate::fernloeschen::ausfuehren(self).await;
            return;
        }
        if !m.tippen.is_empty() {
            self.tippen_melden(m.tippen);
        }
        if let Some(b) = &self.beobachter {
            for g in m.chats {
                b.chat_geaendert(g);
            }
            if m.kontakte {
                b.kontakte_geaendert();
            }
        }
    }

    /// Background work while unlocked: relay pushes (`neu` → fetch that chat or the inbox),
    /// queued sends and the self-destruct sweep every minute.
    pub(crate) fn hintergrund_starten(self: &Arc<Self>) {
        let schwach = Arc::downgrade(self);
        let mut ereignisse = self.relais.ereignisse();
        let aufgabe = tokio::spawn(async move {
            let mut takt = tokio::time::interval(Duration::from_millis(selbstloeschen::FEGEN_MS));
            loop {
                let ereignis = tokio::select! {
                    _ = takt.tick() => None,
                    e = ereignisse.recv() => match e {
                        Ok(v) => Some(v),
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(_) => return,
                    },
                };
                let Some(k) = schwach.upgrade() else { return };
                let _schritt = crate::ausgang::Zaehler::neu(&k.schritte);
                let _ = k.hintergrund_schritt(ereignis).await;
                // An event queued before going to the background still fetches (FE-11).
                k.relais_im_hintergrund_schliessen().await;
            }
        });
        if let Some(alt) = self
            .hintergrund
            .lock()
            .expect("hintergrund")
            .replace(aufgabe)
        {
            alt.abort();
        }
    }

    async fn hintergrund_schritt(&self, ereignis: Option<Value>) -> Ergebnis<()> {
        // BA-20: in the foreground the relay socket is kept open (pushes need it); after
        // `getrennt` at once, otherwise on every tick (the reconnect delay of `Relais` applies).
        let getrennt = ereignis
            .as_ref()
            .is_some_and(|v| v.get("typ").and_then(Value::as_str) == Some("getrennt"));
        if (ereignis.is_none() || getrennt) && self.im_vordergrund() {
            self.relais_halten().await;
        }
        if getrennt {
            return Ok(());
        }
        match ereignis {
            None => {
                // Chats with a queue go to the background outbox, which waits for the network
                // without the account lock (BA-33 R4); only the account chat drains here.
                let anstossen = mit_lauf!(self, l, {
                    async {
                        fegen(&mut l)?;
                        let mut anstossen = Vec::new();
                        for g in teilnahme::alle_chats(l.e)? {
                            let mut c = chat_laden(&l, &g)?;
                            let t = teilnahme::teilnahme(l.e, &g)?;
                            if !senden::hat_ausgang(&l, &c, &t)? {
                                continue;
                            }
                            if t.ist_konto() {
                                let _ = senden::ausgang_jetzt(&mut l, &mut c).await;
                                chat_sichern(&mut l, &c)?;
                            } else {
                                anstossen.push(g);
                            }
                        }
                        Ok::<_, KlientFehler>(anstossen)
                    }
                    .await
                })?;
                for g in anstossen {
                    self.ausgang_anstossen(g);
                }
                Ok(())
            }
            Some(v) => {
                let ziel = v.get("ziel").and_then(Value::as_str).unwrap_or("");
                match v.get("typ").and_then(Value::as_str) {
                    Some("neu") if ziel == "gruppe" => {
                        let Some(p) = v.get("postfach").and_then(Value::as_str) else {
                            return Ok(());
                        };
                        // The fetch waits for its replies without the account lock (BA-33 R4).
                        let g = mit_lauf!(self, l, teilnahme::zu_postfach(l.e, p))?;
                        match g {
                            Some(g) => self.ohne_sperre_abholen(&g).await,
                            None => Ok(()),
                        }
                    }
                    Some("neu") => {
                        let vorher = mit_lauf!(self, l, teilnahme::alle_chats(l.e))?;
                        let r = mit_lauf!(self, l, beziehung::eingang_abholen(&mut l).await);
                        self.beigetretene_abonnieren(&vorher).await?;
                        r.map(|_| ())
                    }
                    // Ephemeral typing signal of a member (AE-23): memory only.
                    Some("tippt") if ziel == "gruppe" => {
                        let p = v.get("postfach").and_then(Value::as_str);
                        let d = v.get("daten").and_then(Value::as_str);
                        let (Some(p), Some(Ok(daten))) = (p, d.map(crate::api::aus_b64)) else {
                            return Ok(());
                        };
                        mit_lauf!(self, l, {
                            if let Some(g) = teilnahme::zu_postfach(l.e, p)? {
                                let mut c = chat_laden(&l, &g)?;
                                empfangen::fluechtig_verarbeiten(&mut l, &mut c, &daten)?;
                            }
                            Ok(())
                        })
                    }
                    _ => Ok(()),
                }
            }
        }
    }

    /// After unlock (local work): closes one-time messages left open and migrates what BA-18
    /// kept for messaging (pairing snapshot, own-device/group Welcomes).
    pub(crate) async fn vorbereiten(&self) -> Ergebnis<()> {
        mit_lauf!(self, l, {
            einmal::offene_schliessen(&mut l)?;
            if let Some(roh) = l.e.tresor.lesen(crate::kopplung::STAND)? {
                l.e.tresor.entfernen(crate::kopplung::STAND)?;
                if let Ok(d) = serde_json::from_slice::<Value>(&roh) {
                    let _ = kontogruppe::kopplung_uebernehmen(&mut l, &d);
                }
            }
            if let Some(w) = l.e.tresor.lesen_json::<Vec<String>>(beziehung::WARTEND)? {
                l.e.tresor.entfernen(beziehung::WARTEND)?;
                for u in w {
                    if let Ok(b) = crate::api::aus_b64(&u) {
                        let _ = beziehung::umschlag_verarbeiten(&mut l, &b).await;
                    }
                }
            }
            Ok(())
        })
    }

    /// Sends the queue of chat `gruppe` in a background task (optimistic sending, receipts);
    /// what fails stays queued for the next tick.
    pub(crate) fn ausgang_anstossen(&self, gruppe: String) {
        let Some(k) = self.selbst.upgrade() else {
            return;
        };
        {
            let mut laeuft = self
                .ausgang_laeuft
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(nochmal) = laeuft.get_mut(&gruppe) {
                // One worker per chat; it runs once more when done.
                *nochmal = true;
                return;
            }
            laeuft.insert(gruppe.clone(), false);
        }
        tokio::spawn(async move {
            let mut fehlversuche = 0u32;
            loop {
                let r = k.ausgang_durchlauf(&gruppe).await;
                // Network gone (connect failed or stalled): retry with the relay's backoff
                // instead of waiting for the next sweep (BA-33 R4), a few times.
                if matches!(r, Err(KlientFehler::Netzwerk { .. })) && fehlversuche < 5 {
                    tokio::time::sleep(crate::relais::wartezeit(fehlversuche, 0.5)).await;
                    fehlversuche += 1;
                    // Sent by a push fetch meanwhile: do not open the socket for nothing
                    // (in the background the server would count the device as online, FE-15).
                    if k.ausgang_wartet(&gruppe).await {
                        continue;
                    }
                }
                {
                    let mut laeuft = k.ausgang_laeuft.lock().unwrap_or_else(|e| e.into_inner());
                    match laeuft.get_mut(&gruppe) {
                        Some(nochmal) if *nochmal => {
                            *nochmal = false;
                            continue;
                        }
                        _ => {
                            laeuft.remove(&gruppe);
                        }
                    }
                }
                k.relais_im_hintergrund_schliessen().await;
                return;
            }
        });
    }

    /// Sends what chat `gruppe` has queued, one item per round trip: encrypt and send under the
    /// account lock, await the relay's reply without it, book the result under it again. So
    /// a stalled relay never blocks enqueueing or reading (BA-33 R). The account chat (sync
    /// items) still goes through [`senden::ausgang`].
    async fn ausgang_durchlauf(&self, gruppe: &str) -> Ergebnis<()> {
        let mut versuch = 0;
        loop {
            self.ohne_sperre_verbinden().await?;
            let unterwegs = mit_lauf!(self, l, {
                async {
                    if teilnahme::teilnahme(l.e, gruppe)?.ist_konto() {
                        let _ = senden::ausgang(&mut l, gruppe).await;
                        return Ok(None);
                    }
                    senden::naechster(&mut l, gruppe).await
                }
                .await
            })?;
            let Some(u) = unterwegs else {
                return Ok(());
            };
            let antwort = self.relais.antwort(u.ausstehend).await;
            let weiter = mit_lauf!(
                self,
                l,
                senden::verbuchen(
                    &mut l,
                    gruppe,
                    u.posten,
                    u.tippt_vorher,
                    antwort,
                    &mut versuch
                )
                .await
            );
            self.relais.ausgang_freigeben(gruppe);
            match weiter? {
                senden::Weiter::Naechster => {}
                senden::Weiter::Abholen => self.ohne_sperre_abholen(gruppe).await?,
            }
        }
    }

    /// Opens the relay socket without holding the account lock while the network is slow
    /// (BA-33 R4): the session token is copied under a short lock; only a missing or expired
    /// session logs in under the lock as before.
    pub(crate) async fn ohne_sperre_verbinden(&self) -> Ergebnis<()> {
        if self.relais.ist_verbunden().await {
            return Ok(());
        }
        // Before the token: a lock from here on voids this connect.
        let sperrungen = self.relais.sperrungen().await;
        let token = {
            let o = self.offen().await?;
            o.server.token().map(str::to_owned)
        };
        if self
            .relais
            .verbinden_ohne_konto(&self.api, token, sperrungen)
            .await?
        {
            return Ok(());
        }
        mit_lauf!(self, l, l.relais.sicherstellen(l.api, l.e).await)
    }

    /// Fetch whose network waits happen without the account lock (BA-33 R4: stale-epoch
    /// recovery of the outbox, server pushes): request built and reply applied under the
    /// lock, both requests sent and awaited without it.
    pub(crate) async fn ohne_sperre_abholen(&self, gruppe: &str) -> Ergebnis<()> {
        loop {
            let Some(anfrage) = mit_lauf!(self, l, empfangen::abholen_vorbereiten(&mut l, gruppe))?
            else {
                return Ok(());
            };
            let antwort = self.ohne_sperre_anfrage("abholen", anfrage).await;
            let (quittung, mehr) = mit_lauf!(
                self,
                l,
                empfangen::abholen_einbuchen(&mut l, gruppe, antwort).await
            )?;
            if let Some(q) = quittung {
                let a = self.ohne_sperre_anfrage("quittieren", q).await?;
                mit_lauf!(self, l, empfangen::quittung_einbuchen(&mut l, gruppe, &a))?;
            }
            if !mehr {
                return Ok(());
            }
        }
    }

    /// One relay request without the account lock. In the background other runs close the
    /// socket after themselves (BA-20), so a socket gone before sending is opened again
    /// (twice at most).
    async fn ohne_sperre_anfrage(&self, typ: &str, felder: Value) -> Ergebnis<Value> {
        let mut versuch = 0;
        loop {
            self.ohne_sperre_verbinden().await?;
            match self.relais.abschicken_offen(typ, felder.clone()).await {
                Ok(a) => return self.relais.antwort(a).await,
                Err(KlientFehler::Netzwerk { .. }) if versuch < 2 => versuch += 1,
                Err(f) => return Err(f),
            }
        }
    }

    /// Drains `gruppe` once no background deposit of it is in flight any more (up to three
    /// rounds), for calls that report the deposit (BA-33 R4).
    pub(crate) async fn nachsenden(&self, gruppe: &str) {
        let _ = self.nachsenden_runden(gruppe).await;
    }

    async fn nachsenden_runden(&self, gruppe: &str) -> Ergebnis<()> {
        for _ in 0..3 {
            self.ausgang_abwarten(gruppe).await;
            let fertig: Ergebnis<bool> = mit_lauf!(self, l, {
                async {
                    if l.relais.ausgang_belegt(gruppe) {
                        return Ok(false);
                    }
                    let _ = senden::ausgang(&mut l, gruppe).await;
                    Ok(true)
                }
                .await
            });
            if !matches!(fertig, Ok(false)) {
                return Ok(());
            }
        }
        Ok(())
    }

    /// Waits (at most the relay timeout) until no background deposit of `gruppe` is in flight.
    async fn ausgang_abwarten(&self, gruppe: &str) {
        let _ = tokio::time::timeout(Duration::from_secs(35), async {
            while self.relais.ausgang_belegt(gruppe) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
    }

    /// As [`Self::ausgang_anstossen`] for every chat with something queued.
    pub(crate) fn ausgang_anstossen_alle(&self) {
        let Some(k) = self.selbst.upgrade() else {
            return;
        };
        tokio::spawn(async move {
            let chats: Ergebnis<Vec<String>> = async {
                mit_lauf!(k, l, {
                    // Contacts and groups set up in the background get the „off“ notice too.
                    crate::quittungen::neue_chats_ansagen(&mut l)?;
                    let mut chats = Vec::new();
                    for g in teilnahme::alle_chats(l.e)? {
                        let c = chat_laden(&l, &g)?;
                        let t = teilnahme::teilnahme(l.e, &g)?;
                        if senden::hat_ausgang(&l, &c, &t)? {
                            chats.push(g);
                        }
                    }
                    Ok(chats)
                })
            }
            .await;
            for g in chats.unwrap_or_default() {
                k.ausgang_anstossen(g);
            }
        });
    }

    pub(crate) fn hintergrund_beenden(&self) {
        if let Some(a) = self.hintergrund.lock().expect("hintergrund").take() {
            a.abort();
        }
    }

    /// Makes `einwerfen` fail (`Offline`) or hang (`Haengt`) in tests.
    #[doc(hidden)]
    pub fn einwerfen_stoeren(&self, s: crate::relais::Stoerung) {
        self.relais.stoeren(s);
    }

    /// Ends the background worker and waits until the fetches of new chats and the outbox workers
    /// are done: afterwards only the calls themselves fire UI events (tests only).
    #[doc(hidden)]
    pub async fn hintergrund_beendet_fuer_tests(&self) {
        let aufgabe = self.hintergrund.lock().expect("hintergrund").take();
        if let Some(a) = aufgabe {
            a.abort();
            let _ = a.await;
        }
        let ruht = || {
            self.abos.lock().expect("abos").is_empty()
                && self.ausgang_laeuft.lock().expect("ausgang").is_empty()
        };
        while !ruht() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// One synchronous drain attempt of chat `gruppe` (tests, BA-33 R4).
    #[doc(hidden)]
    pub async fn ausgang_fuer_tests(&self, gruppe: String) {
        let _: Ergebnis<()> =
            async { mit_lauf!(self, l, senden::ausgang(&mut l, &gruppe).await) }.await;
    }

    /// Closes the relay socket without locking (tests, BA-33 R4).
    #[doc(hidden)]
    pub async fn relais_trennen_fuer_tests(&self) {
        self.relais.trennen().await;
    }

    /// Queues a Welcome for a device inbox in chat `gruppe` (tests, BA-33 R4).
    #[doc(hidden)]
    pub async fn welcome_einreihen_fuer_tests(
        &self,
        gruppe: String,
        postfach: String,
        daten: String,
    ) -> Ergebnis<()> {
        mit_lauf!(self, l, {
            let mut c = chat_laden(&l, &gruppe)?;
            c.welcome_ausgang
                .push(inhalt::Umschlagziel { postfach, daten });
            chat_sichern(&mut l, &c)
        })
    }

    /// Number of `einwerfen` requests this client started (tests).
    #[doc(hidden)]
    pub fn einwuerfe_fuer_tests(&self) -> u64 {
        self.relais.einwuerfe()
    }

    /// The queued control messages of a chat (tests).
    #[doc(hidden)]
    pub async fn steuer_ausgang_fuer_tests(&self, gruppe: String) -> Ergebnis<Vec<Value>> {
        mit_lauf!(self, l, chat_laden(&l, &gruppe).map(|c| c.steuer_ausgang))
    }

    /// Moves the test clock forward (self-destruct tests).
    #[doc(hidden)]
    pub fn uhr_vorstellen(&self, ms: i64) {
        self.versatz.fetch_add(ms, Ordering::Relaxed);
    }

    /// Runs the self-destruct sweep now (tests); returns how many messages were deleted.
    #[doc(hidden)]
    pub async fn fegen_fuer_tests(&self) -> Ergebnis<usize> {
        mit_lauf!(self, l, fegen(&mut l))
    }
}

#[uniffi::export(async_runtime = "tokio")]
impl Klient {
    /// Chat list (contacts and groups), newest activity first.
    pub async fn chats(&self) -> Ergebnis<Vec<Chatzeile>> {
        if self.ist_attrappe() {
            return Ok(Vec::new());
        }
        mit_lauf!(self, l, uebersicht(&l))
    }

    /// Messages of a chat, oldest first.
    pub async fn nachrichten(&self, gruppe: String) -> Ergebnis<Vec<NachrichtAnsicht>> {
        if self.ist_attrappe() {
            return Ok(Vec::new());
        }
        mit_lauf!(self, l, {
            teilnahme::teilnahme(l.e, &gruppe)?;
            let c = chat_laden(&l, &gruppe)?;
            let kontakte = kontakte::alle(&l.e.tresor)?;
            let jetzt = l.jetzt();
            Ok(ansichten(l.e, &c, &kontakte, jetzt))
        })
    }

    /// Sends a text message (`einmal`: one-time view, AE-04). Offline it stays queued
    /// („wird gesendet“) and goes out later.
    pub async fn senden(
        &self,
        gruppe: String,
        text: String,
        einmal: bool,
    ) -> Ergebnis<NachrichtAnsicht> {
        let text = senden::text_pruefen(&text, false)?;
        let n = mit_lauf!(
            self,
            l,
            senden::einreihen(&mut l, &gruppe, text, None, einmal)
        )?;
        // This call reports the deposit: while a background deposit of this chat is in flight
        // the queue belongs to the worker, so wait for it without the lock and drain after.
        for _ in 0..3 {
            self.ausgang_abwarten(&gruppe).await;
            let fertig = mit_lauf!(self, l, {
                async {
                    if l.relais.ausgang_belegt(&gruppe) {
                        return Ok::<_, KlientFehler>(None);
                    }
                    let _ = senden::ausgang(&mut l, &gruppe).await;
                    let c = chat_laden(&l, &gruppe)?;
                    let n = c.nachrichten.iter().find(|x| x.id == n.id).unwrap_or(&n);
                    let jetzt = l.jetzt();
                    Ok(Some(ansicht(l.e, &c, n, &[], jetzt)))
                }
                .await
            })?;
            if let Some(a) = fertig {
                return Ok(a);
            }
        }
        mit_lauf!(self, l, {
            let c = chat_laden(&l, &gruppe)?;
            let n = c.nachrichten.iter().find(|x| x.id == n.id).unwrap_or(&n);
            let jetzt = l.jetzt();
            Ok(ansicht(l.e, &c, n, &[], jetzt))
        })
    }

    /// Optimistic send (AE-23): queues a text message and returns at once with
    /// `Sendestatus::Sendet`; it goes out in the background (retried with the queue, the UI
    /// gets `chat_geaendert` when the state changes), so the next one can be typed right away.
    pub async fn senden_im_hintergrund(
        &self,
        gruppe: String,
        text: String,
        einmal: bool,
    ) -> Ergebnis<NachrichtAnsicht> {
        let text = senden::text_pruefen(&text, false)?;
        let a = mit_lauf!(self, l, {
            let n = senden::einreihen(&mut l, &gruppe, text, None, einmal)?;
            let c = chat_laden(&l, &gruppe)?;
            let jetzt = l.jetzt();
            Ok::<_, KlientFehler>(ansicht(l.e, &c, &n, &[], jetzt))
        })?;
        self.ausgang_anstossen(gruppe);
        Ok(a)
    }

    /// Queues a message in state `Fehler` again (after the user tapped „Erneut senden“).
    pub async fn erneut_senden(&self, gruppe: String, nachricht: String) -> Ergebnis<()> {
        mit_lauf!(self, l, senden::erneut(&mut l, &gruppe, &nachricht))?;
        self.ausgang_anstossen(gruppe);
        Ok(())
    }

    /// Marks all received messages of a chat as viewed now (chat open and visible) and, with
    /// read receipts on for both, reports the position with `gelesen` (in the background).
    pub async fn ansehen(&self, gruppe: String) -> Ergebnis<()> {
        let senden = mit_lauf!(self, l, {
            let mut c = chat_laden(&l, &gruppe)?;
            let jetzt = l.jetzt();
            let mut neu = false;
            for n in c.nachrichten.iter_mut().filter(|n| n.angesehen.is_none()) {
                n.angesehen = Some(jetzt);
                neu = true;
            }
            let gelesen = teilnahme::finden(l.e, &gruppe)?.is_some_and(|t| !t.ist_konto())
                && crate::quittungen::gelesen_einreihen(&mut l, &mut c)?;
            if neu || gelesen {
                chat_sichern(&mut l, &c)?;
            }
            Ok::<_, KlientFehler>(gelesen)
        })?;
        if senden {
            self.ausgang_anstossen(gruppe);
        }
        Ok(())
    }

    /// Notification tap (AE-23): fetches chat `gruppe` now and always fires `chat_geaendert`
    /// for it, so a chat that is already open refreshes without leaving it. Offline the event
    /// still comes (the stored messages are shown) and the error is returned.
    pub async fn chat_neu_laden(&self, gruppe: String) -> Ergebnis<()> {
        if self.ist_attrappe() {
            return Ok(());
        }
        mit_lauf!(self, l, {
            let t = teilnahme::teilnahme(l.e, &gruppe)?;
            let mut c = chat_laden(&l, &gruppe)?;
            l.geaendert.insert(gruppe.clone());
            let r = empfangen::abholen_jetzt(&mut l, &mut c).await;
            if r.is_ok() && senden::hat_ausgang(&l, &c, &t)? {
                let _ = senden::ausgang_jetzt(&mut l, &mut c).await;
            }
            chat_sichern(&mut l, &c)?;
            r
        })
    }

    /// Self-destruct rule in force in a chat.
    pub async fn chat_regel(&self, gruppe: String) -> Ergebnis<Regel> {
        mit_lauf!(self, l, {
            let c = chat_laden(&l, &gruppe)?;
            Ok(regel(l.e, &c))
        })
    }

    /// Sets the self-destruct rule of a chat for both sides (`None` = defaults again).
    pub async fn chat_regel_setzen(&self, gruppe: String, regel: Option<Regel>) -> Ergebnis<()> {
        mit_lauf!(self, l, {
            senden::regel_einreihen(&mut l, &gruppe, regel)?;
            let _ = senden::ausgang(&mut l, &gruppe).await;
            Ok(())
        })
    }

    /// Fetches one chat now.
    pub async fn abholen(&self, gruppe: String) -> Ergebnis<()> {
        let (r, steuer) = mit_lauf!(self, l, {
            let mut c = chat_laden(&l, &gruppe)?;
            let r = empfangen::abholen_jetzt(&mut l, &mut c).await;
            chat_sichern(&mut l, &c)?;
            let wartet = !c.steuer_ausgang.is_empty()
                || c.nachrichten
                    .iter()
                    .any(|n| n.zustand == Some(Zustellung::WirdGesendet) && !n.fehler);
            Ok::<_, KlientFehler>((r, wartet))
        })?;
        if steuer {
            // Signals queued while processing (e.g. the reply to a member turning receipts on)
            // and messages still waiting go out in the background (the fetch proved the relay
            // answers again).
            self.ausgang_anstossen(gruppe);
        }
        r
    }

    /// Full sync: device inbox, every chat (fetch, queued sends, Update policy), own devices in
    /// every chat, sync items. Call after unlock, in the foreground and on a push.
    pub async fn synchronisieren(&self) -> Ergebnis<()> {
        if self.ist_attrappe() {
            return Err(KlientFehler::netzwerk());
        }
        mit_lauf!(self, l, synchronisieren(&mut l).await)
    }

    /// [`Self::synchronisieren`] after a push; returns the chats that got a new message from
    /// someone else and are not muted (empty: no notification, BA-30).
    pub(crate) async fn synchronisieren_mit_eingang(&self) -> Ergebnis<Vec<String>> {
        if self.ist_attrappe() {
            return Err(KlientFehler::netzwerk());
        }
        mit_lauf!(self, l, {
            let r = synchronisieren(&mut l).await;
            r.map(|()| {
                l.eingegangen
                    .iter()
                    .filter(|g| !crate::stumm::ist_stumm(l.e, g))
                    .cloned()
                    .collect()
            })
        })
    }

    /// Opens a one-time message (AE-04): returns its text (and the file content for
    /// attachments). The content is deleted on [`Klient::einmal_schliessen`] or at the next
    /// unlock.
    pub async fn einmal_oeffnen(
        &self,
        gruppe: String,
        nachricht: String,
    ) -> Ergebnis<einmal::EinmalInhalt> {
        mit_lauf!(self, l, einmal::oeffnen(&mut l, &gruppe, &nachricht).await)
    }

    /// Closes a one-time message: content and file cache are deleted here and – via the
    /// Konto-Gruppe – on the other own devices; the sender gets an encrypted „geöffnet“.
    pub async fn einmal_schliessen(&self, gruppe: String, nachricht: String) -> Ergebnis<()> {
        mit_lauf!(
            self,
            l,
            einmal::schliessen(&mut l, &gruppe, &nachricht).await
        )
    }

    /// Deletes an own message for everyone (AE-20): here at once, on the recipients' and the own
    /// other devices via an encrypted control message.
    pub async fn fuer_alle_loeschen(&self, gruppe: String, nachricht: String) -> Ergebnis<()> {
        mit_lauf!(
            self,
            l,
            steuerung::fuer_alle_loeschen(&mut l, &gruppe, &nachricht).await
        )
    }

    /// Screenshot notice (AE-20): system line and encrypted notice in every given chat;
    /// `beschreibung` says what was captured („Kontaktliste“, „Chat mit …“).
    pub async fn bildschirmfoto_melden(
        &self,
        gruppen: Vec<String>,
        beschreibung: String,
    ) -> Ergebnis<()> {
        mit_lauf!(
            self,
            l,
            steuerung::bildschirmfoto_melden(&mut l, &gruppen, &beschreibung).await
        )
    }

    /// Reports this device's screenshot protection (AE-20) to every chat – call at unlock and
    /// on every change; new chats get it with the next sync.
    pub async fn schutzstatus_setzen(&self, bildschirmschutz: bool) -> Ergebnis<()> {
        mit_lauf!(
            self,
            l,
            steuerung::schutzstatus_setzen(&mut l, bildschirmschutz).await
        )
    }
}
