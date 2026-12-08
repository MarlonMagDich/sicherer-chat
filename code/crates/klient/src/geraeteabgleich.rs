//! Own devices as leaves of every chat (port of `web/src/lib/geraeteabgleich.ts`; BA-09, R-11).
//! `geraete_abgleichen` compares the server's device list with the own leaves of each chat and
//! commits Remove for devices that are gone and Add for devices that are missing (Welcome frame
//! `eigen`, secret = mailbox id). Both are ordinary ordered commits, so concurrent runs on two
//! devices converge.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::api::{aus_b64, b64, feld_b64};
use crate::beziehung::{Rahmen, Rahmenweg, geraete_abrufen, rahmen_kodieren};
use crate::fehler::{Ergebnis, KlientFehler};
use crate::kontogruppe;
use crate::nachrichten::empfangen::abholen_jetzt;
use crate::nachrichten::epochen::Commitausgang;
use crate::nachrichten::inhalt::{Chat, Umschlagziel};
use crate::nachrichten::senden::commit_jetzt;
use crate::nachrichten::teilnahme::{self, Partner};
use crate::nachrichten::{Lauf, chat_laden, chat_sichern};
use crate::netz::Methode;
use crate::sperre::Entsperrt;

const WIEDERHOLUNGEN: usize = 5;

/// MLS device ids (base64url) of all devices of this account on the server.
pub async fn eigene_geraete(l: &mut Lauf<'_>) -> Ergebnis<Vec<String>> {
    let v = l.api.mit(l.e, Methode::Get, "/api/geraete", None).await?;
    let mut aus = Vec::new();
    for g in v
        .get("geraete")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        aus.push(b64(&l.e.kern.ausweis_geraet(&feld_b64(g, "ausweis")?)?));
    }
    Ok(aus)
}

/// Brings every chat in line with the server's device list (MLS ids of all own devices incl.
/// this one). Returns the chats that still miss a device (its key packages are not there yet).
pub async fn geraete_abgleichen(
    l: &mut Lauf<'_>,
    geraete: Option<Vec<String>>,
) -> Ergebnis<Vec<String>> {
    let ids: BTreeSet<String> = match geraete {
        Some(g) => g,
        None => eigene_geraete(l).await?,
    }
    .into_iter()
    .collect();
    let mut offen = Vec::new();
    for gruppe in teilnahme::alle_chats(l.e)? {
        let mut c = chat_laden(l, &gruppe)?;
        let r = mitgliedschaft_abgleichen(l, &mut c, &ids).await;
        chat_sichern(l, &c)?;
        if !matches!(r, Ok(true)) {
            offen.push(gruppe);
        }
    }
    Ok(offen)
}

/// One chat; true when its own leaves match `ids`.
async fn mitgliedschaft_abgleichen(
    l: &mut Lauf<'_>,
    c: &mut Chat,
    ids: &BTreeSet<String>,
) -> Ergebnis<bool> {
    let g = aus_b64(&c.gruppe)?;
    for _ in 0..WIEDERHOLUNGEN {
        abholen_jetzt(l, c).await?;
        if c.beendet || c.gestoert {
            return Ok(true);
        }
        if c.offener_commit.is_some() {
            if commit_jetzt::<fn(&mut Entsperrt) -> _>(l, c, None).await? == Commitausgang::Offen {
                return Err(KlientFehler::netzwerk());
            }
            continue;
        }
        let t = teilnahme::teilnahme(l.e, &c.gruppe)?;
        if matches!(&t.partner, Partner::Gruppe(e) if e.verlassen.is_some()) {
            return Ok(true);
        }
        let selbst = l.e.kern.identitaet()?;
        let ich = kontogruppe::geraet_id(l);
        let eigene: Vec<_> =
            l.e.kern
                .mitglieder(&g)?
                .into_iter()
                .filter(|m| m.identitaet == selbst)
                .collect();
        let weg: Vec<u32> = eigene
            .iter()
            .filter(|m| {
                let id = b64(&m.geraet_id);
                !ids.contains(&id) && id != ich
            })
            .map(|m| m.index)
            .collect();
        let vorhanden: BTreeSet<String> = eigene.iter().map(|m| b64(&m.geraet_id)).collect();
        let fehlend: Vec<String> = ids.difference(&vorhanden).cloned().collect();
        let r = if !weg.is_empty() {
            let g = g.clone();
            commit_jetzt(
                l,
                c,
                Some(move |e: &mut Entsperrt| Ok(Some((e.kern.entfernen(&g, &weg)?, Vec::new())))),
            )
            .await?
        } else if !fehlend.is_empty() {
            let neu = eigene_pakete(l, &fehlend, &selbst).await?;
            if neu.is_empty() {
                return Ok(false);
            }
            let (g, postfach) = (g.clone(), aus_b64(&t.postfach.id)?);
            commit_jetzt(
                l,
                c,
                Some(move |e: &mut Entsperrt| {
                    let pakete: Vec<&[u8]> = neu.iter().map(|x| x.paket.as_slice()).collect();
                    let ausgang = e.kern.hinzufuegen(&g, &pakete)?;
                    let welcome = ausgang
                        .welcome
                        .clone()
                        .ok_or_else(|| KlientFehler::intern("kein welcome"))?;
                    let rahmen = rahmen_kodieren(&Rahmen {
                        weg: Rahmenweg::Eigen,
                        geheimnis: postfach,
                        welcome,
                    })?;
                    let mut umschlaege = Vec::new();
                    for x in &neu {
                        let daten = e.kern.verschliessen(
                            &x.ausweis,
                            &selbst,
                            kern::umschlag::Art::Welcome,
                            &rahmen,
                        )?;
                        umschlaege.push(Umschlagziel {
                            postfach: b64(&x.postfach),
                            daten: b64(&daten),
                        });
                    }
                    Ok(Some((ausgang, umschlaege)))
                }),
            )
            .await?
        } else {
            return Ok(true);
        };
        if r == Commitausgang::Offen {
            return Err(KlientFehler::netzwerk());
        }
    }
    Ok(false)
}

pub struct EigenesPaket {
    pub paket: Vec<u8>,
    pub ausweis: Vec<u8>,
    pub postfach: Vec<u8>,
}

/// Key packages of the given own devices from the directory (each call consumes one).
async fn eigene_pakete(
    l: &mut Lauf<'_>,
    ids: &[String],
    selbst: &[u8],
) -> Ergebnis<Vec<EigenesPaket>> {
    let name = l.e.daten.name.clone();
    let geraete = match geraete_abrufen(l.api, l.e, &name).await {
        Err(f) if f.code() == Some("nicht_gefunden") => return Ok(Vec::new()),
        r => r?,
    };
    let mut aus = Vec::new();
    for x in geraete {
        let Ok(info) = l.e.kern.paket_info(&x.paket) else {
            continue;
        };
        if info.benutzername != name || info.identitaet != selbst {
            continue;
        }
        if ids.contains(&b64(&info.geraet_id)) {
            aus.push(EigenesPaket {
                paket: x.paket,
                ausweis: x.ausweis,
                postfach: x.postfach,
            });
        }
    }
    Ok(aus)
}
