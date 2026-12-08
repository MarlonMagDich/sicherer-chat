//! Relationship setup (port of `web/src/lib/beziehung.ts` and `rahmen.ts`; R-03, R-10). The
//! initiator fetches the other account's key packages, creates a 2-member MLS group (all devices
//! of both accounts as leaves), registers the group mailbox with exporter-derived id and token,
//! and sends the Welcome in an X-Wing envelope:
//!
//! - QR in person and invite code: to every device inbox of the contact (envelope art 1). The
//!   frame carries the one-time QR secret or the code, so the recipient joins automatically
//!   (QR → „verifiziert“ on both sides, code → „unverifiziert“).
//! - Username: into the contact-request mailbox of the account (envelope art 2). The recipient
//!   joins locally to learn the authenticated name and identity and shows it under „Anfragen“.
//!
//! Frame: `u8 version=1 ‖ u8 weg (1 qr, 2 code, 3 name, 4 own device, 5 group) ‖ u8 n ‖
//! secret[n] ‖ Welcome`. Frames 4 and 5 (own devices, groups) are kept in record `wartend` for
//! messaging (BA-19); blocking (BA-14 in the web client) follows there too.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::{Api, aus_b64, b64, feld, feld_b64};
use crate::fehler::{Ergebnis, KlientFehler};
use crate::kontakte::{self, Gruppenpostfach, Kontakt, KontaktGeraet, Kontaktzustand, Weg};
use crate::konto::{self, url_teil};
use crate::nachrichten::Lauf;
use crate::netz::Methode;
use crate::relais::Relais;
use crate::sperre::Entsperrt;

/// Validity of an own QR secret.
pub const QR_GUELTIG_MS: u64 = 15 * 60_000;
/// Own invite codes are remembered as long as the server keeps them valid.
pub const CODE_GUELTIG_MS: u64 = 24 * 3_600_000;
const LOKAL: &str = "beziehungen";
/// Envelopes for messaging (own-device and group Welcomes), processed from BA-19 on.
/// BA-18 kept own-device/group Welcome envelopes here; migrated once after unlock (BA-19).
pub const WARTEND: &str = "wartend";
const QR_PRAEFIX: &str = "sicherer-chat:kontakt:1:";

pub fn jetzt_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn fehler(text: &str) -> KlientFehler {
    KlientFehler::eingabe(text)
}

// ---- frame and QR formats ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rahmenweg {
    Qr = 1,
    Code = 2,
    Name = 3,
    Eigen = 4,
    Gruppe = 5,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rahmen {
    pub weg: Rahmenweg,
    pub geheimnis: Vec<u8>,
    pub welcome: Vec<u8>,
}

pub fn rahmen_kodieren(r: &Rahmen) -> Ergebnis<Vec<u8>> {
    let n = u8::try_from(r.geheimnis.len()).map_err(|_| KlientFehler::intern("geheimnis"))?;
    Ok([&[1, r.weg as u8, n][..], &r.geheimnis, &r.welcome].concat())
}

pub fn rahmen_lesen(d: &[u8]) -> Option<Rahmen> {
    let n = usize::from(*d.get(2)?);
    let weg = match d.get(1)? {
        1 => Rahmenweg::Qr,
        2 => Rahmenweg::Code,
        3 => Rahmenweg::Name,
        4 => Rahmenweg::Eigen,
        5 => Rahmenweg::Gruppe,
        _ => return None,
    };
    if d[0] != 1 || d.len() < 4 + n {
        return None;
    }
    Some(Rahmen {
        weg,
        geheimnis: d[3..3 + n].to_vec(),
        welcome: d[3 + n..].to_vec(),
    })
}

/// Canonical contact code (case, dashes, spaces, o/0 and i/l/1 forgiven).
pub fn code_normal(code: &str) -> String {
    code.to_lowercase()
        .chars()
        .filter(|c| *c != '-' && !c.is_whitespace())
        .map(|c| match c {
            'o' => '0',
            'i' | 'l' => '1',
            c => c,
        })
        .collect()
}

/// In-person contact QR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrKontakt {
    pub name: String,
    pub fingerabdruck: [u8; 16],
    pub geheimnis: [u8; 16],
}

pub fn qr_kodieren(q: &QrKontakt) -> String {
    format!(
        "{QR_PRAEFIX}{}:{}:{}",
        q.name,
        b64(&q.fingerabdruck),
        b64(&q.geheimnis)
    )
}

pub fn qr_lesen(text: &str) -> Option<QrKontakt> {
    let teile: Vec<&str> = text.trim().strip_prefix(QR_PRAEFIX)?.split(':').collect();
    let [name, fp, g] = teile.as_slice() else {
        return None;
    };
    if !crate::passphrase::name_gueltig(name) {
        return None;
    }
    Some(QrKontakt {
        name: (*name).to_owned(),
        fingerabdruck: aus_b64(fp).ok()?.try_into().ok()?,
        geheimnis: aus_b64(g).ok()?.try_into().ok()?,
    })
}

/// QR secret as sent: a trailing 1 marks a QR read from a photo (PC-03, „unverifiziert“).
fn qr_geheimnis_senden(g: &[u8], aus_foto: bool) -> Vec<u8> {
    if aus_foto {
        [g, &[1]].concat()
    } else {
        g.to_vec()
    }
}

fn qr_geheimnis_lesen(g: &[u8]) -> (&[u8], bool) {
    if g.len() == 17 && g[16] == 1 {
        (&g[..16], true)
    } else {
        (g, false)
    }
}

// ---- local secrets and pending requests ----

#[derive(Clone, Serialize, Deserialize)]
struct Befristet {
    wert: String,
    bis: u64,
}

/// Pending contact request (the group is already joined locally).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Anfrage {
    pub gruppe: String,
    pub name: String,
    pub identitaet: String,
    pub postfach: Gruppenpostfach,
    pub eingegangen: u64,
}

/// Request as shown under „Anfragen“.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AnfrageAnsicht {
    pub gruppe: String,
    pub name: String,
    pub eingegangen_ms: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct Lokal {
    qr: Vec<Befristet>,
    codes: Vec<Befristet>,
    anfragen: Vec<Anfrage>,
}

fn lokal_lesen(e: &Entsperrt) -> Ergebnis<Lokal> {
    let mut l: Lokal = e.tresor.lesen_json(LOKAL)?.unwrap_or_default();
    let jetzt = jetzt_ms();
    l.qr.retain(|q| q.bis > jetzt);
    l.codes.retain(|c| c.bis > jetzt);
    Ok(l)
}

fn lokal_schreiben(e: &Entsperrt, l: &Lokal) -> Ergebnis<()> {
    e.tresor.schreiben_json(LOKAL, l)
}

pub fn anfragen(e: &Entsperrt) -> Ergebnis<Vec<Anfrage>> {
    Ok(lokal_lesen(e)?.anfragen)
}

/// Own in-person QR text with a fresh one-time secret (valid 15 min).
pub fn eigener_qr(e: &Entsperrt) -> Ergebnis<String> {
    let mut g = [0u8; 16];
    getrandom::fill(&mut g).map_err(|_| KlientFehler::intern("zufall"))?;
    let mut l = lokal_lesen(e)?;
    l.qr.push(Befristet {
        wert: b64(&g),
        bis: jetzt_ms() + QR_GUELTIG_MS,
    });
    lokal_schreiben(e, &l)?;
    let fingerabdruck = kontakte::fingerabdruck(&e.kern.identitaet()?);
    Ok(qr_kodieren(&QrKontakt {
        name: e.daten.name.clone(),
        fingerabdruck,
        geheimnis: g,
    }))
}

/// Creates a contact invite code on the server and remembers it locally.
pub async fn code_erstellen(api: &Api, e: &mut Entsperrt) -> Ergebnis<String> {
    let v = api.mit(e, Methode::Post, "/api/kontaktcodes", None).await?;
    let code = feld(&v, "code")?.to_owned();
    let mut l = lokal_lesen(e)?;
    l.codes.push(Befristet {
        wert: code_normal(&code),
        bis: jetzt_ms() + CODE_GUELTIG_MS,
    });
    lokal_schreiben(e, &l)?;
    Ok(code)
}

// ---- initiator ----

pub(crate) struct FremdesGeraet {
    pub ausweis: Vec<u8>,
    pub postfach: Vec<u8>,
    pub paket: Vec<u8>,
}

/// Key packages of every device of `name` (each call consumes one per device).
pub(crate) async fn geraete_abrufen(
    api: &Api,
    e: &mut Entsperrt,
    name: &str,
) -> Ergebnis<Vec<FremdesGeraet>> {
    let v = api
        .mit(
            e,
            Methode::Get,
            &format!("/api/schluesselpakete/{}", url_teil(name)),
            None,
        )
        .await?;
    v.get("geraete")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|g| {
            Ok(FremdesGeraet {
                ausweis: feld_b64(g, "credential")?,
                postfach: feld_b64(g, "postfach")?,
                paket: feld_b64(g, "schluesselpaket")?,
            })
        })
        .collect()
}

/// Optional inputs of [`aufbauen`].
#[derive(Default)]
pub struct Aufbau {
    /// QR secret or code (raw).
    pub geheimnis: Vec<u8>,
    /// Expected identity fingerprint from an in-person QR (mismatch → abort, nothing sent).
    pub fingerabdruck: Option<[u8; 16]>,
    /// The QR came from a photo, not a live scan → „unverifiziert“ on both sides (PC-03).
    pub aus_foto: bool,
}

/// Sets up the relationship with account `name`.
pub async fn aufbauen(
    api: &Api,
    relais: &Relais,
    e: &mut Entsperrt,
    name: &str,
    weg: Weg,
    o: Aufbau,
) -> Ergebnis<Kontakt> {
    if name == e.daten.name {
        return Err(fehler("Das bist du selbst."));
    }
    if kontakte::zu_name(&e.tresor, name)?.is_some() {
        return Err(KlientFehler::Eingabe {
            text: format!("{name} ist schon ein Kontakt."),
        });
    }
    let geraete = match geraete_abrufen(api, e, name).await {
        Err(f) if f.code() == Some("nicht_gefunden") => {
            return Err(fehler("Diesen Benutzernamen gibt es nicht."));
        }
        r => r?,
    };
    let infos = geraete
        .iter()
        .map(|g| e.kern.paket_info(&g.paket))
        .collect::<Result<Vec<_>, _>>()?;
    let Some(identitaet) = infos.first().map(|i| i.identitaet.clone()) else {
        return Err(fehler("Die Schlüssel dieses Kontos sind widersprüchlich."));
    };
    if infos
        .iter()
        .any(|i| i.benutzername != name || i.identitaet != identitaet)
    {
        return Err(fehler("Die Schlüssel dieses Kontos sind widersprüchlich."));
    }
    if o.fingerabdruck
        .is_some_and(|f| f != kontakte::fingerabdruck(&identitaet))
    {
        return Err(fehler(
            "Der QR-Code passt nicht zu den Schlüsseln dieses Kontos.",
        ));
    }
    let selbst = e.kern.identitaet()?;
    let eigener_name = e.daten.name.clone();
    let mut eigene = Vec::new();
    let vom_server = match geraete_abrufen(api, e, &eigener_name).await {
        Err(f) if f.code() == Some("nicht_gefunden") => Vec::new(),
        r => r?,
    };
    for g in vom_server {
        // PA-06: only key packages co-signed by this account (the server picks the list).
        if e.kern
            .paket_info(&g.paket)
            .is_ok_and(|i| i.identitaet == selbst)
        {
            eigene.push(g);
        }
    }

    let gruppe = e.kern.gruppe_erstellen()?;
    let r = aufbauen_in_gruppe(
        api,
        relais,
        e,
        &gruppe,
        name,
        weg,
        &o,
        &geraete,
        &eigene,
        &identitaet,
        &selbst,
        &infos,
    )
    .await;
    if r.is_err() {
        let _ = e.kern.gruppe_loeschen(&gruppe);
        let _ = konto::speichern(e);
    }
    r
}

#[allow(clippy::too_many_arguments)]
async fn aufbauen_in_gruppe(
    api: &Api,
    relais: &Relais,
    e: &mut Entsperrt,
    gruppe: &[u8],
    name: &str,
    weg: Weg,
    o: &Aufbau,
    geraete: &[FremdesGeraet],
    eigene: &[FremdesGeraet],
    identitaet: &[u8],
    selbst: &[u8],
    infos: &[kern::sitzung::Mitglied],
) -> Ergebnis<Kontakt> {
    let pakete: Vec<&[u8]> = geraete
        .iter()
        .chain(eigene)
        .map(|g| g.paket.as_slice())
        .collect();
    let ausgang = e.kern.hinzufuegen(gruppe, &pakete)?;
    // No mailbox exists yet, so nobody can race this commit: merge it right away.
    e.kern.bestaetigt(gruppe)?;
    let welcome = ausgang
        .welcome
        .ok_or_else(|| KlientFehler::intern("kein welcome"))?;
    let p = e.kern.postfach(gruppe)?;
    konto::speichern(e)?;
    relais
        .anfrage(
            api,
            e,
            "gruppe_anlegen",
            json!({ "postfach": b64(&p.id), "token": b64(p.token.as_ref()), "epoche": p.epoche }),
        )
        .await?;

    let (rweg, geheimnis) = match weg {
        Weg::Qr => (Rahmenweg::Qr, qr_geheimnis_senden(&o.geheimnis, o.aus_foto)),
        Weg::Code => (
            Rahmenweg::Code,
            code_normal(&String::from_utf8_lossy(&o.geheimnis)).into_bytes(),
        ),
        Weg::Name => (Rahmenweg::Name, Vec::new()),
    };
    let rahmen = rahmen_kodieren(&Rahmen {
        weg: rweg,
        geheimnis,
        welcome: welcome.clone(),
    })?;
    for g in geraete {
        if weg == Weg::Name {
            let daten = b64(&e.kern.verschliessen(
                &g.ausweis,
                identitaet,
                kern::umschlag::Art::Kontaktanfrage,
                &rahmen,
            )?);
            relais
                .anfrage(
                    api,
                    e,
                    "einwerfen",
                    json!({ "ziel": "anfrage", "name": name, "daten": daten }),
                )
                .await?;
        } else {
            let daten = b64(&e.kern.verschliessen(
                &g.ausweis,
                identitaet,
                kern::umschlag::Art::Welcome,
                &rahmen,
            )?);
            relais
                .anfrage(
                    api,
                    e,
                    "einwerfen",
                    json!({ "ziel": "geraet", "postfach": b64(&g.postfach), "daten": daten }),
                )
                .await?;
        }
    }
    if !eigene.is_empty() {
        let r = rahmen_kodieren(&Rahmen {
            weg: Rahmenweg::Eigen,
            geheimnis: p.id.to_vec(),
            welcome,
        })?;
        for g in eigene {
            let daten =
                b64(&e
                    .kern
                    .verschliessen(&g.ausweis, selbst, kern::umschlag::Art::Welcome, &r)?);
            relais
                .anfrage(
                    api,
                    e,
                    "einwerfen",
                    json!({ "ziel": "geraet", "postfach": b64(&g.postfach), "daten": daten }),
                )
                .await?;
        }
    }
    let k = Kontakt {
        name: name.to_owned(),
        identitaet: b64(identitaet),
        zustand: if weg == Weg::Qr && !o.aus_foto {
            Kontaktzustand::Verifiziert
        } else {
            Kontaktzustand::Unverifiziert
        },
        neue_identitaet: None,
        vorher: None,
        gruppe: b64(gruppe),
        postfach: Gruppenpostfach {
            id: b64(&p.id),
            token: b64(p.token.as_ref()),
            epoche: p.epoche,
        },
        geraete: infos.iter().map(KontaktGeraet::von).collect(),
        weg,
        angelegt: jetzt_ms(),
        neues_geraet: false,
    };
    let k = kontakte::speichern(&e.tresor, k)?;
    konto::speichern(e)?;
    Ok(k)
}

/// Scans an in-person QR (live camera or `aus_foto`).
pub async fn qr_scannen(
    api: &Api,
    relais: &Relais,
    e: &mut Entsperrt,
    text: &str,
    aus_foto: bool,
) -> Ergebnis<Kontakt> {
    let q = qr_lesen(text).ok_or_else(|| fehler("Das ist kein Kontakt-QR-Code dieser App."))?;
    let o = Aufbau {
        geheimnis: q.geheimnis.to_vec(),
        fingerabdruck: Some(q.fingerabdruck),
        aus_foto,
    };
    aufbauen(api, relais, e, &q.name, Weg::Qr, o).await
}

/// Redeems an invite code and sets up the relationship with its creator.
pub async fn code_einloesen(
    api: &Api,
    relais: &Relais,
    e: &mut Entsperrt,
    code: &str,
) -> Ergebnis<Kontakt> {
    let v = api
        .mit(
            e,
            Methode::Post,
            "/api/kontaktcodes/einloesen",
            Some(&json!({ "code": code.trim() })),
        )
        .await?;
    let name = feld(&v, "name")?.to_owned();
    let o = Aufbau {
        geheimnis: code.trim().as_bytes().to_vec(),
        ..Aufbau::default()
    };
    aufbauen(api, relais, e, &name, Weg::Code, o).await
}

// ---- recipient ----

/// Fetches and processes device inbox and contact-request mailbox. Returns new contacts.
pub async fn eingang_abholen(l: &mut Lauf<'_>) -> Ergebnis<Vec<Kontakt>> {
    let mut neu = Vec::new();
    let (api, relais) = (l.api, l.relais);
    let token = b64(&konto::postfach_token(l.e)?);
    for ziel in [
        json!({ "ziel": "geraet", "token": token }),
        json!({ "ziel": "anfrage" }),
    ] {
        loop {
            let a = relais.anfrage(api, l.e, "abholen", ziel.clone()).await?;
            let eintraege = a
                .get("eintraege")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut letzte = None;
            for x in &eintraege {
                if let Some(d) = x
                    .get("daten")
                    .and_then(Value::as_str)
                    .and_then(|d| aus_b64(d).ok())
                    && let Ok(Some(k)) = umschlag_verarbeiten(l, &d).await
                {
                    neu.push(k);
                }
                letzte = x.get("seq").and_then(Value::as_u64).or(letzte);
            }
            let Some(bis) = letzte else { break };
            let mut q = ziel.clone();
            q["bis"] = json!(bis);
            relais.anfrage(api, l.e, "quittieren", q).await?;
            if l.loeschbefehl {
                return Ok(neu);
            }
            if a.get("mehr").and_then(Value::as_bool) != Some(true) {
                break;
            }
        }
    }
    Ok(neu)
}

/// One envelope: joins the group if it is addressed to this device. Envelopes for other devices
/// of this account fail to open and are skipped silently.
pub async fn umschlag_verarbeiten(l: &mut Lauf<'_>, umschlag: &[u8]) -> Ergebnis<Option<Kontakt>> {
    let api = l.api;
    let Ok((art, nutzlast)) = l.e.kern.oeffnen(umschlag) else {
        return Ok(None);
    };
    if art == kern::umschlag::Art::Loeschbefehl {
        crate::fernloeschen::pruefen(l, &nutzlast)?;
        return Ok(None);
    }
    let Some(r) = rahmen_lesen(&nutzlast) else {
        return Ok(None);
    };
    if art != kern::umschlag::Art::Welcome && matches!(r.weg, Rahmenweg::Eigen | Rahmenweg::Gruppe)
    {
        return Ok(None);
    }
    match r.weg {
        // Own other devices: only chats announced in the Konto-Gruppe (eigeneswelcome.rs).
        Rahmenweg::Eigen => {
            crate::eigeneswelcome::eigenes_welcome(l, &r.geheimnis, &r.welcome)?;
            return Ok(None);
        }
        Rahmenweg::Gruppe => {
            let jetzt = l.jetzt();
            if crate::gruppen::liste::welcome_annehmen(l.e, &r.welcome, &r.geheimnis, jetzt)?
                .is_some()
            {
                l.kontakte_geaendert = true;
            }
            return Ok(None);
        }
        _ => {}
    }
    let e = &mut *l.e;
    let gruppe = e.kern.beitreten(&r.welcome)?;
    let id = b64(&gruppe);
    let ergebnis = annehmen_pruefen(api, e, &gruppe, &id, art, &r).await;
    match ergebnis {
        Ok(Some(k)) => Ok(Some(k)),
        Ok(None) => {
            konto::speichern(e)?;
            Ok(None)
        }
        Err(_) => {
            let _ = e.kern.gruppe_loeschen(&gruppe);
            konto::speichern(e)?;
            Ok(None)
        }
    }
}

/// Checks a joined contact group; `Err` = discard the group, `Ok(None)` = pending request.
async fn annehmen_pruefen(
    api: &Api,
    e: &mut Entsperrt,
    gruppe: &[u8],
    id: &str,
    art: kern::umschlag::Art,
    r: &Rahmen,
) -> Ergebnis<Option<Kontakt>> {
    let verwerfen = || KlientFehler::intern("verworfen");
    let selbst = e.kern.identitaet()?;
    let fremde: Vec<_> = e
        .kern
        .mitglieder(gruppe)?
        .into_iter()
        .filter(|m| m.identitaet != selbst)
        .collect();
    // A contact group holds exactly one other account.
    let erste = fremde.first().ok_or_else(verwerfen)?;
    if fremde
        .iter()
        .any(|m| m.benutzername != erste.benutzername || m.identitaet != erste.identitaet)
    {
        return Err(verwerfen());
    }
    let (name, identitaet) = (erste.benutzername.clone(), erste.identitaet.clone());
    if kontakte::zu_gruppe(&e.tresor, id)?.is_some()
        || kontakte::zu_name(&e.tresor, &name)?.is_some()
    {
        return Err(verwerfen());
    }
    // Blocked accounts (BA-14, BA-22): discarded unseen, the sender learns nothing.
    if crate::melden::ist_blockiert(&e.tresor, &b64(&identitaet))? {
        return Err(verwerfen());
    }
    // The username in the credential is self-asserted: the server directory entry of that name
    // must belong to the same account (PA2-02). Lookup errors discard too (fail closed).
    if !name_gehoert(api, e, &name, &identitaet)
        .await
        .unwrap_or(false)
    {
        return Err(verwerfen());
    }
    let mut l = lokal_lesen(e)?;
    if l.anfragen.iter().any(|a| a.name == name) {
        return Err(verwerfen());
    }
    let mut weg = None;
    let mut aus_foto = false;
    if art == kern::umschlag::Art::Welcome && r.weg == Rahmenweg::Qr {
        let (g, foto) = qr_geheimnis_lesen(&r.geheimnis);
        if let Some(i) =
            l.qr.iter()
                .position(|x| aus_b64(&x.wert).is_ok_and(|w| w == g))
        {
            l.qr.remove(i);
            weg = Some(Weg::Qr);
            aus_foto = foto;
        }
    } else if art == kern::umschlag::Art::Welcome && r.weg == Rahmenweg::Code {
        let code = String::from_utf8_lossy(&r.geheimnis).into_owned();
        if let Some(i) = l.codes.iter().position(|c| c.wert == code) {
            l.codes.remove(i);
            weg = Some(Weg::Code);
        }
    }
    let p = e.kern.postfach(gruppe)?;
    let postfach = Gruppenpostfach {
        id: b64(&p.id),
        token: b64(p.token.as_ref()),
        epoche: p.epoche,
    };
    let Some(weg) = weg else {
        // Username request, or a Welcome without a matching secret: ask the user.
        l.anfragen.push(Anfrage {
            gruppe: id.to_owned(),
            name,
            identitaet: b64(&identitaet),
            postfach,
            eingegangen: jetzt_ms(),
        });
        lokal_schreiben(e, &l)?;
        return Ok(None);
    };
    lokal_schreiben(e, &l)?;
    let k = Kontakt {
        name,
        identitaet: b64(&identitaet),
        zustand: if weg == Weg::Qr && !aus_foto {
            Kontaktzustand::Verifiziert
        } else {
            Kontaktzustand::Unverifiziert
        },
        neue_identitaet: None,
        vorher: None,
        gruppe: id.to_owned(),
        postfach,
        geraete: fremde.iter().map(KontaktGeraet::von).collect(),
        weg,
        angelegt: jetzt_ms(),
        neues_geraet: false,
    };
    let k = kontakte::speichern(&e.tresor, k)?;
    konto::speichern(e)?;
    Ok(Some(k))
}

/// Whether the directory entry of `name` holds an inbox certificate of account `identitaet`.
async fn name_gehoert(
    api: &Api,
    e: &mut Entsperrt,
    name: &str,
    identitaet: &[u8],
) -> Ergebnis<bool> {
    let v = api
        .mit(
            e,
            Methode::Get,
            &format!("/api/verzeichnis/{}", url_teil(name)),
            None,
        )
        .await?;
    for a in v
        .get("ausweise")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(a) = a.as_str().and_then(|a| aus_b64(a).ok())
            && e.kern.ausweis_von(&a, identitaet)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// „Annehmen“: the request becomes a contact (unverified).
pub fn annehmen(e: &mut Entsperrt, gruppe: &str) -> Ergebnis<Kontakt> {
    let mut l = lokal_lesen(e)?;
    let a = l
        .anfragen
        .iter()
        .find(|x| x.gruppe == gruppe)
        .cloned()
        .ok_or_else(|| fehler("Diese Anfrage gibt es nicht mehr."))?;
    let g = aus_b64(gruppe)?;
    let selbst = e.kern.identitaet()?;
    let fremde: Vec<_> = e
        .kern
        .mitglieder(&g)?
        .into_iter()
        .filter(|m| m.identitaet != selbst)
        .collect();
    let k = Kontakt {
        name: a.name,
        identitaet: a.identitaet,
        zustand: Kontaktzustand::Unverifiziert,
        neue_identitaet: None,
        vorher: None,
        gruppe: a.gruppe,
        postfach: a.postfach,
        geraete: fremde.iter().map(KontaktGeraet::von).collect(),
        weg: Weg::Name,
        angelegt: jetzt_ms(),
        neues_geraet: false,
    };
    let k = kontakte::speichern(&e.tresor, k)?;
    l.anfragen.retain(|x| x.gruppe != gruppe);
    lokal_schreiben(e, &l)?;
    Ok(k)
}

/// „Ablehnen“: deletes the joined group locally; the sender is not told.
pub fn ablehnen(e: &mut Entsperrt, gruppe: &str) -> Ergebnis<()> {
    let mut l = lokal_lesen(e)?;
    l.anfragen.retain(|x| x.gruppe != gruppe);
    lokal_schreiben(e, &l)?;
    let _ = e.kern.gruppe_loeschen(&aus_b64(gruppe)?);
    konto::speichern(e)
}

/// Deletes a contact: removes the group mailbox on the server (the 2-member group cannot go on
/// without it), deletes the group's MLS state locally and drops the contact.
pub async fn kontakt_loeschen(
    api: &Api,
    relais: &Relais,
    e: &mut Entsperrt,
    gruppe: &str,
) -> Ergebnis<()> {
    let Some(k) = kontakte::zu_gruppe(&e.tresor, gruppe)? else {
        return Ok(());
    };
    match relais
        .anfrage(
            api,
            e,
            "gruppe_loeschen",
            json!({ "postfach": k.postfach.id, "token": k.postfach.token }),
        )
        .await
    {
        Err(f) if f.code() != Some("nicht_gefunden") => return Err(f),
        _ => {}
    }
    let _ = e.kern.gruppe_loeschen(&aus_b64(gruppe)?);
    kontakte::entfernen(&e.tresor, gruppe)?;
    konto::speichern(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rahmen_und_qr() {
        let r = Rahmen {
            weg: Rahmenweg::Code,
            geheimnis: b"abc".to_vec(),
            welcome: vec![9; 5],
        };
        assert_eq!(rahmen_lesen(&rahmen_kodieren(&r).unwrap()), Some(r));
        assert!(rahmen_lesen(&[2, 1, 0, 0]).is_none());
        assert!(rahmen_lesen(&[1, 9, 0, 0]).is_none());
        assert!(rahmen_lesen(&[1, 1, 5, 0]).is_none());
        let q = QrKontakt {
            name: "anna".into(),
            fingerabdruck: [1; 16],
            geheimnis: [2; 16],
        };
        assert_eq!(qr_lesen(&qr_kodieren(&q)), Some(q));
        assert!(qr_lesen("sicherer-chat:kontakt:1:Anna:AQ:Ag").is_none());
        assert_eq!(code_normal("AbcD-oIl 1"), "abcd0111");
        assert_eq!(
            qr_geheimnis_lesen(&qr_geheimnis_senden(&[5; 16], true)),
            (&[5u8; 16][..], true)
        );
        assert_eq!(
            qr_geheimnis_lesen(&qr_geheimnis_senden(&[5; 16], false)),
            (&[5u8; 16][..], false)
        );
    }
}
