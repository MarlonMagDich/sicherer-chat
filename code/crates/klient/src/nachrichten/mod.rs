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
}

/// What a run reports to the UI after the state lock is released.
#[derive(Default)]
pub struct Meldungen {
    pub chats: BTreeSet<String>,
    pub kontakte: bool,
    pub loeschbefehl: bool,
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
        steuer_ausgang: Vec::new(),
        vorschlaege: false,
        welcome_ausgang: Vec::new(),
        gestoert: false,
        ohne_schutz: Default::default(),
        schutz_gesendet: None,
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

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NachrichtAnsicht {
    pub id: String,
    pub eigen: bool,
    /// Empty for a one-time message (until opened with `einmal_oeffnen`) and placeholders.
    pub text: String,
    /// Sender clock, ms.
    pub zeit_ms: u64,
    pub zustand: Option<Zustellung>,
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

    pub(crate) fn hintergrund_beenden(&self) {
        if let Some(a) = self.hintergrund.lock().expect("hintergrund").take() {
            a.abort();
        }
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
            Ok(c.nachrichten
                .iter()
                .map(|n| ansicht(l.e, &c, n, &kontakte, jetzt))
                .collect::<Vec<_>>())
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
        mit_lauf!(self, l, {
            let n = senden::einreihen(&mut l, &gruppe, text, None, einmal)?;
            let _ = senden::ausgang(&mut l, &gruppe).await;
            let c = chat_laden(&l, &gruppe)?;
            let n = c.nachrichten.iter().find(|x| x.id == n.id).unwrap_or(&n);
            let jetzt = l.jetzt();
            Ok(ansicht(l.e, &c, n, &[], jetzt))
        })
    }

    /// Marks all received messages of a chat as viewed now (chat open and visible).
    pub async fn ansehen(&self, gruppe: String) -> Ergebnis<()> {
        mit_lauf!(self, l, {
            let mut c = chat_laden(&l, &gruppe)?;
            let jetzt = l.jetzt();
            let mut neu = false;
            for n in c.nachrichten.iter_mut().filter(|n| n.angesehen.is_none()) {
                n.angesehen = Some(jetzt);
                neu = true;
            }
            if neu {
                chat_sichern(&mut l, &c)?;
            }
            Ok(())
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
        mit_lauf!(self, l, {
            let mut c = chat_laden(&l, &gruppe)?;
            let r = empfangen::abholen_jetzt(&mut l, &mut c).await;
            chat_sichern(&mut l, &c)?;
            r
        })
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
