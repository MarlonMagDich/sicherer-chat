//! Own-device Welcomes (port of `web/src/lib/eigeneswelcome.ts` and the Welcome part of
//! `kontogruppe.ts`; BA-09). A Welcome in frame `eigen` (secret = mailbox id) joins only a chat
//! announced by a sync item (or the Konto-Gruppe named in the pairing package), only with the
//! announced group id, and only when its GroupInfo was signed by a leaf of this account (BA-13
//! PA2-01). Unannounced ones wait up to 4 days for their item.

use crate::abgleich::{
    self, Eintrag, MAX_WARTEND, Stand, WARTEND_MS, Wartend, gruppen_wert_lesen, kontakt_wert_lesen,
};
use crate::api::{aus_b64, b64};
use crate::fehler::Ergebnis;
use crate::gruppen::liste::{
    self, Gruppeneintrag, MAX_MITGLIEDER, gruppenname_sauber, mitglieder_gruppieren,
};
use crate::kontakte::{self, Gruppenpostfach, Kontakt, KontaktGeraet, Weg};
use crate::konto;
use crate::kontogruppe;
use crate::nachrichten::Lauf;
use crate::nachrichten::teilnahme;

/// What an own-device Welcome for a mailbox id is for.
enum Ziel {
    Unbekannt,
    Vorhanden,
    Konto(String),
    Kontakt(String, Eintrag),
    Gruppe(String, Eintrag),
}

fn ziel_von(l: &Lauf<'_>, s: &Stand, postfach: &str) -> Ergebnis<Ziel> {
    if let Some(kg) = s
        .konto_gruppe
        .as_ref()
        .filter(|k| k.postfach_id == postfach)
    {
        return Ok(if kg.postfach.is_some() {
            Ziel::Vorhanden
        } else {
            Ziel::Konto(kg.gruppe.clone())
        });
    }
    for e in s.eintraege.values() {
        if e.w.is_null() || e.w.get("postfach").and_then(|p| p.as_str()) != Some(postfach) {
            continue;
        }
        if let Some(g) = e.s.strip_prefix("kontakt:") {
            return Ok(if kontakte::zu_gruppe(&l.e.tresor, g)?.is_some() {
                Ziel::Vorhanden
            } else {
                Ziel::Kontakt(g.to_owned(), e.clone())
            });
        }
        if let Some(g) = e.s.strip_prefix("gruppe:") {
            return Ok(if liste::zu_gruppe(&l.e.tresor, g)?.is_some() {
                Ziel::Vorhanden
            } else {
                Ziel::Gruppe(g.to_owned(), e.clone())
            });
        }
    }
    Ok(Ziel::Unbekannt)
}

/// Welcome from an own device: joins if announced, else waits for the item.
pub fn eigenes_welcome(l: &mut Lauf<'_>, postfach_id: &[u8], welcome: &[u8]) -> Ergebnis<()> {
    if postfach_id.len() != 32 {
        return Ok(());
    }
    let mut s = abgleich::stand_lesen(&l.e.tresor)?;
    s.wartend.push(Wartend {
        postfach: b64(postfach_id),
        welcome: b64(welcome),
        zeit: l.jetzt(),
    });
    let n = s.wartend.len();
    if n > MAX_WARTEND {
        s.wartend.drain(..n - MAX_WARTEND);
    }
    abgleich::stand_schreiben(&l.e.tresor, &s)?;
    wartende_verarbeiten(l)
}

pub fn wartende_verarbeiten(l: &mut Lauf<'_>) -> Ergebnis<()> {
    let liste = abgleich::stand_lesen(&l.e.tresor)?.wartend;
    let jetzt = l.jetzt();
    let mut bleiben = Vec::new();
    for w in liste {
        let s = abgleich::stand_lesen(&l.e.tresor)?;
        match ziel_von(l, &s, &w.postfach)? {
            Ziel::Unbekannt => {
                if jetzt.saturating_sub(w.zeit) < WARTEND_MS {
                    bleiben.push(w);
                }
            }
            Ziel::Vorhanden => {}
            z => {
                if let Ok(welcome) = aus_b64(&w.welcome)
                    && beitreten(l, z, &w.postfach, &welcome).unwrap_or(false)
                {
                    l.kontakte_geaendert = true;
                }
            }
        }
    }
    let mut s = abgleich::stand_lesen(&l.e.tresor)?;
    s.wartend = bleiben;
    abgleich::stand_schreiben(&l.e.tresor, &s)
}

/// Joins and creates the local record (announced group id, signed by an own device).
fn beitreten(l: &mut Lauf<'_>, z: Ziel, postfach: &str, welcome: &[u8]) -> Ergebnis<bool> {
    let ziel_gruppe = match &z {
        Ziel::Konto(g) | Ziel::Kontakt(g, _) | Ziel::Gruppe(g, _) => g.clone(),
        _ => return Ok(false),
    };
    // Never replace the state of a chat this device already has.
    if teilnahme::finden(l.e, &ziel_gruppe)?.is_some() {
        return Ok(false);
    }
    let (g, absender) = l.e.kern.beitreten_mit_absender(welcome)?;
    let selbst = l.e.kern.identitaet()?;
    let mitglieder = l.e.kern.mitglieder(&g)?;
    let ok = b64(&g) == ziel_gruppe
        && mitglieder
            .iter()
            .any(|m| m.index == absender && m.identitaet == selbst);
    let angenommen = ok && aufnehmen(l, &z, &g, postfach, &selbst, &mitglieder)?;
    if !angenommen && teilnahme::finden(l.e, &b64(&g))?.is_none() {
        let _ = l.e.kern.gruppe_loeschen(&g);
    }
    konto::speichern(l.e)?;
    Ok(angenommen)
}

fn aufnehmen(
    l: &mut Lauf<'_>,
    z: &Ziel,
    g: &[u8],
    postfach: &str,
    selbst: &[u8],
    mitglieder: &[kern::sitzung::Mitglied],
) -> Ergebnis<bool> {
    let p = l.e.kern.postfach(g)?;
    let pf = Gruppenpostfach {
        id: postfach.to_owned(),
        token: b64(p.token.as_ref()),
        epoche: p.epoche,
    };
    match z {
        Ziel::Konto(_) => {
            if mitglieder.iter().any(|m| m.identitaet != selbst) {
                return Ok(false);
            }
            let mut s = abgleich::stand_lesen(&l.e.tresor)?;
            if let Some(kg) = s.konto_gruppe.as_mut() {
                kg.postfach = Some(pf);
            }
            // Items this device wrote before it could reach the others (its device name).
            let ich = kontogruppe::geraet_id(l);
            let eigene: Vec<Eintrag> = s
                .eintraege
                .values()
                .filter(|e| e.g == ich)
                .cloned()
                .collect();
            if !eigene.is_empty() {
                kontogruppe::versenden(l, &mut s, &eigene)?;
            }
            abgleich::stand_schreiben(&l.e.tresor, &s)?;
        }
        Ziel::Kontakt(gruppe, e) => {
            let Some(w) = kontakt_wert_lesen(&e.w) else {
                return Ok(false);
            };
            let fremd: Vec<_> = mitglieder
                .iter()
                .filter(|m| m.identitaet != selbst)
                .collect();
            if fremd.is_empty()
                || fremd
                    .iter()
                    .any(|m| b64(&m.identitaet) != w.identitaet || m.benutzername != w.name)
            {
                return Ok(false);
            }
            kontakte::speichern(
                &l.e.tresor,
                Kontakt {
                    name: w.name,
                    identitaet: w.identitaet,
                    zustand: w.zustand,
                    neue_identitaet: None,
                    vorher: None,
                    gruppe: gruppe.clone(),
                    postfach: pf,
                    geraete: fremd.iter().map(|m| KontaktGeraet::von(m)).collect(),
                    weg: w.weg,
                    angelegt: w.angelegt,
                    neues_geraet: false,
                    // Still the epoch the request was made in: this account asked by name.
                    angefragt: w.weg == Weg::Name && p.epoche == 1,
                },
            )?;
        }
        Ziel::Gruppe(gruppe, e) => {
            let w = gruppen_wert_lesen(&e.w);
            let name = gruppenname_sauber(l.e.kern.gruppenname(g)?.as_deref());
            let gm = mitglieder_gruppieren(mitglieder, selbst);
            let (Some(w), Some(name)) = (w, name) else {
                return Ok(false);
            };
            if gm.len() > MAX_MITGLIEDER {
                return Ok(false);
            }
            let jetzt = l.jetzt();
            liste::speichern(
                &l.e.tresor,
                Gruppeneintrag {
                    gruppe: gruppe.clone(),
                    name,
                    postfach: pf,
                    admin: gm.iter().any(|m| m.eigen && m.admin),
                    mitglieder: gm,
                    angelegt: if w.angelegt > 0 { w.angelegt } else { jetzt },
                    verlassen: None,
                },
            )?;
        }
        Ziel::Unbekannt | Ziel::Vorhanden => return Ok(false),
    }
    Ok(true)
}
