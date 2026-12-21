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
    // A chat that starts while „Lesebestätigungen“ is off tells the other side right away
    // (BA-33 R2), so a new contact never sends positions or typing before it knows.
    let ist_konto = teilnahme::finden(l.e, gruppe)?.is_some_and(|t| t.ist_konto());
    let steuer_ausgang = if !ist_konto && !crate::quittungen::eigen_an(l.e, gruppe) {
        vec![
            inhalt::Inhalt::Gelesen {
                id: inhalt::neue_id()?,
                zeit: l.jetzt(),
                bis: Vec::new(),
                an: false,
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
        gelesen_von: Default::default(),
        quittungen_aus_von: Default::default(),
        gelesen_gesendet: None,
        tippt_seit_einwurf: 0,
        folge: 0,
    })
}

pub fn chat_sichern(l: &mut Lauf<'_>, c: &Chat) -> Ergebnis<()> {
    l.e.tresor.schreiben_json(&chat_name(&c.gruppe), c)?;
    l.geaendert.insert(c.gruppe.clone());
    Ok(())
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

/// Delivery position ([`Nachricht::folge`]) up to which every required reader has read the own
/// messages (AE-23), `None` without one or while this side has read receipts off. Uses the
/// local delivery order, not the timestamp-sorted list, so a later message with an earlier
/// (skewed) timestamp never falls into the range. 1:1: the contact; groups: every other member
/// who has not reported them off (at least one).
pub fn lesegrenze(e: &Entsperrt, c: &Chat) -> Option<u64> {
    if !crate::quittungen::eigen_an(e, &c.gruppe) || c.gelesen_von.is_empty() {
        return None;
    }
    let t = teilnahme::finden(e, &c.gruppe).ok().flatten()?;
    let leser: Vec<String> = match &t.partner {
        teilnahme::Partner::Kontakt(k) => vec![k.identitaet.clone()],
        teilnahme::Partner::Gruppe(g) => g
            .mitglieder
            .iter()
            .filter(|m| !m.eigen && !c.quittungen_aus_von.contains(&m.identitaet))
            .map(|m| m.identitaet.clone())
            .collect(),
        teilnahme::Partner::Konto => return None,
    };
    if leser.is_empty() {
        return None;
    }
    leser
        .iter()
        .map(|w| {
            let bis = &c.gelesen_von.get(w)?.bis;
            c.nachrichten.iter().find(|n| &n.id == bis).map(|n| n.folge)
        })
        .collect::<Option<Vec<u64>>>()?
        .into_iter()
        .min()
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
    /// System line (screenshot notice, AE-20): show `text` centered, no bubble, no menu.
    pub system: bool,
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
    let gelesen = gelesen_bis(n, lesegrenze(e, c));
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
        .map(|n| ansicht_mit(e, c, n, kontakte, jetzt, gelesen_bis(n, grenze)))
        .collect()
}

/// Whether own message `n` lies inside the read range `grenze` (delivery order).
fn gelesen_bis(n: &Nachricht, grenze: Option<u64>) -> bool {
    n.eigen && !n.system && grenze.is_some_and(|g| n.folge <= g)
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
            .filter(|n| !n.eigen && n.angesehen.is_none())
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
                let _ = k.hintergrund_schritt(ereignis).await;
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
            None => mit_lauf!(self, l, {
                fegen(&mut l)?;
                for g in teilnahme::alle_chats(l.e)? {
                    let mut c = chat_laden(&l, &g)?;
                    let t = teilnahme::teilnahme(l.e, &g)?;
                    if senden::hat_ausgang(&l, &c, &t)? {
                        let _ = senden::ausgang_jetzt(&mut l, &mut c).await;
                        chat_sichern(&mut l, &c)?;
                    }
                }
                Ok(())
            }),
            Some(v) => {
                let ziel = v.get("ziel").and_then(Value::as_str).unwrap_or("");
                match v.get("typ").and_then(Value::as_str) {
                    Some("neu") if ziel == "gruppe" => {
                        let Some(p) = v.get("postfach").and_then(Value::as_str) else {
                            return Ok(());
                        };
                        mit_lauf!(self, l, {
                            if let Some(g) = teilnahme::zu_postfach(l.e, p)? {
                                let mut c = chat_laden(&l, &g)?;
                                let r = empfangen::abholen_jetzt(&mut l, &mut c).await;
                                chat_sichern(&mut l, &c)?;
                                r?;
                            }
                            Ok(())
                        })
                    }
                    Some("neu") => mit_lauf!(
                        self,
                        l,
                        beziehung::eingang_abholen(&mut l).await.map(|_| ())
                    ),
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
            loop {
                let _ = k.ausgang_durchlauf(&gruppe).await;
                let mut laeuft = k.ausgang_laeuft.lock().unwrap_or_else(|e| e.into_inner());
                match laeuft.get_mut(&gruppe) {
                    Some(nochmal) if *nochmal => *nochmal = false,
                    _ => {
                        laeuft.remove(&gruppe);
                        return;
                    }
                }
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
            let weiter = weiter?;
            if !weiter {
                return Ok(());
            }
        }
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
