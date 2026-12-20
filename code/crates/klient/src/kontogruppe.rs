//! „Konto-Gruppe“ sync (port of the sync part of `web/src/lib/kontogruppe.ts`; BA-09, R-11): an
//! MLS group whose leaves are only this account's devices, with its own mailbox like any chat
//! (hidden from the chat list). It carries the sync items of `abgleich.rs` as content
//! `art: "abgleich"`; only items from own leaves count. Items to send wait in the `abgleich`
//! record (`Stand::ausgang`), so they can be queued while another chat is being processed.

use serde_json::{Value, json};

use crate::abgleich::{
    self, Eintrag, KontoGruppe, Stand, einstellungen_lesen, kontakt_wert, kontakt_wert_lesen,
    setzen, zusammenfuehren, zustand_uebernehmen,
};
use crate::api::{aus_b64, b64};
use crate::fehler::{Ergebnis, KlientFehler};
use crate::gruppen::liste;
use crate::kontakte::{self, Gruppenpostfach};
use crate::nachrichten::inhalt::{Inhalt, neue_id};
use crate::nachrichten::{Lauf, chat_entfernen, senden};
use crate::{beziehung, eigeneswelcome, einmal, konto};

/// Own MLS device id (base64url).
pub fn geraet_id(l: &Lauf<'_>) -> String {
    b64(&l.e.kern.geraet_id())
}

/// Stamps local changes not yet recorded as items and queues them.
pub fn lokal_erfassen(l: &mut Lauf<'_>) -> Ergebnis<Vec<Eintrag>> {
    let mut s = abgleich::stand_lesen(&l.e.tresor)?;
    let g = geraet_id(l);
    let jetzt = l.jetzt();
    let mut neu = Vec::new();
    let mut satz = |s: &mut Stand, schluessel: String, wert: Value| {
        if let Some(e) = setzen(s, &schluessel, wert, &g, jetzt) {
            neu.push(e);
        }
    };
    for k in kontakte::alle(&l.e.tresor)? {
        satz(
            &mut s,
            format!("kontakt:{}", k.gruppe),
            kontakt_wert(&k).json(),
        );
    }
    for e in liste::alle(&l.e.tresor)? {
        if e.verlassen.is_none() {
            satz(
                &mut s,
                format!("gruppe:{}", e.gruppe),
                json!({ "postfach": e.postfach.id, "angelegt": e.angelegt }),
            );
        }
    }
    let regel = l.e.daten.einstellungen.selbstloeschen;
    satz(
        &mut s,
        "einstellungen".into(),
        json!({ "selbstloeschen": regel }),
    );
    if !neu.is_empty() {
        versenden(l, &mut s, &neu)?;
    }
    abgleich::stand_schreiben(&l.e.tresor, &s)?;
    Ok(neu)
}

/// Derives items from the local state; changed ones go to the other devices after the run.
pub fn abgleichen(l: &mut Lauf<'_>) -> Ergebnis<Vec<Eintrag>> {
    lokal_erfassen(l)
}

/// Sets one item explicitly (deletion: `null`, device names, „geöffnet“) and queues it.
pub fn eintrag_setzen(l: &mut Lauf<'_>, schluessel: &str, wert: Value) -> Ergebnis<()> {
    let mut s = abgleich::stand_lesen(&l.e.tresor)?;
    let (g, jetzt) = (geraet_id(l), l.jetzt());
    if let Some(e) = setzen(&mut s, schluessel, wert, &g, jetzt) {
        versenden(l, &mut s, &[e])?;
    }
    abgleich::stand_schreiben(&l.e.tresor, &s)
}

/// Queues items as one sync message for the Konto-Gruppe (sent after the run or on reconnect).
pub fn versenden(l: &mut Lauf<'_>, s: &mut Stand, liste: &[Eintrag]) -> Ergebnis<()> {
    if s.konto_gruppe.as_ref().is_none_or(|k| k.postfach.is_none()) {
        return Ok(());
    }
    let eintraege = liste
        .iter()
        .map(|e| serde_json::to_value(e).map_err(|_| KlientFehler::intern("json")))
        .collect::<Ergebnis<Vec<_>>>()?;
    for teil in eintraege.chunks(crate::nachrichten::inhalt::MAX_ABGLEICH) {
        s.ausgang.push(
            Inhalt::Abgleich {
                id: neue_id()?,
                zeit: l.jetzt(),
                eintraege: teil.to_vec(),
            }
            .json(),
        );
    }
    l.konto_senden = true;
    Ok(())
}

/// Sends the Konto-Gruppe's queue; offline it stays queued.
pub async fn ausgang(l: &mut Lauf<'_>) -> Ergebnis<()> {
    let kg = abgleich::stand_lesen(&l.e.tresor)?.konto_gruppe;
    match kg {
        Some(kg) if kg.postfach.is_some() => senden::ausgang(l, &kg.gruppe).await,
        _ => Ok(()),
    }
}

/// Merges received items (last writer wins) and applies the winners locally.
pub fn eintraege_anwenden(l: &mut Lauf<'_>, liste: &[Value], lokal_zuerst: bool) -> Ergebnis<()> {
    // A local change made before this arrived must not lose against an older remote item just
    // because it has not been stamped yet.
    if lokal_zuerst {
        lokal_erfassen(l)?;
    }
    let mut s = abgleich::stand_lesen(&l.e.tresor)?;
    let gewonnen = zusammenfuehren(&mut s, liste);
    abgleich::stand_schreiben(&l.e.tresor, &s)?;
    for e in &gewonnen {
        let _ = anwenden(l, e);
    }
    if !gewonnen.is_empty() {
        eigeneswelcome::wartende_verarbeiten(l)?;
        l.kontakte_geaendert = true;
    }
    Ok(())
}

fn anwenden(l: &mut Lauf<'_>, e: &Eintrag) -> Ergebnis<()> {
    let (art, id) = e.s.split_once(':').unwrap_or((e.s.as_str(), ""));
    match art {
        "kontakt" => {
            let k = kontakte::zu_gruppe(&l.e.tresor, id)?;
            if e.w.is_null() {
                if k.is_some() {
                    kontakt_lokal_loeschen(l, id)?;
                }
                return Ok(());
            }
            let Some(w) = kontakt_wert_lesen(&e.w) else {
                return Ok(());
            };
            // Accepted on another device while this one still shows the request.
            if k.is_none() && beziehung::anfragen(l.e)?.iter().any(|a| a.gruppe == id) {
                beziehung::annehmen(l.e, id)?;
            }
            if let Some(jetzt) = kontakte::zu_gruppe(&l.e.tresor, id)?
                && let Some(neu) = zustand_uebernehmen(&jetzt, &w)
            {
                kontakte::speichern(&l.e.tresor, neu)?;
            }
        }
        "einstellungen" => {
            if let Some(r) = einstellungen_lesen(&e.w) {
                l.e.daten.einstellungen.selbstloeschen = r;
                konto::speichern(l.e)?;
            }
        }
        crate::stumm::ART => crate::stumm::anwenden(l, id, &e.w)?,
        crate::quittungen::ART => {
            crate::quittungen::anwenden(l, (!id.is_empty()).then_some(id), &e.w)?
        }
        "geoeffnet" if !e.w.is_null() => {
            if let Some((gruppe, nachricht)) = id.split_once(':') {
                einmal::geoeffnet_anwenden(l, gruppe, nachricht)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Deletes a contact here after it was deleted on another device (mailbox already gone).
fn kontakt_lokal_loeschen(l: &mut Lauf<'_>, gruppe: &str) -> Ergebnis<()> {
    let _ = l.e.kern.gruppe_loeschen(&aus_b64(gruppe)?);
    kontakte::entfernen(&l.e.tresor, gruppe)?;
    chat_entfernen(l, gruppe)?;
    konto::speichern(l.e)
}

// ---- pairing ----

/// Existing device: snapshot for the pairing package (creates the Konto-Gruppe first). Wire
/// format as in the web client: `{v: 1, ticket, kontoGruppe: {gruppe, postfachId}, eintraege}`.
pub async fn kopplungsdaten(l: &mut Lauf<'_>, ticket: &str) -> Ergebnis<Value> {
    let kg = sicherstellen(l).await?;
    abgleichen(l)?;
    let s = abgleich::stand_lesen(&l.e.tresor)?;
    Ok(json!({
        "v": 1,
        "ticket": ticket,
        "kontoGruppe": { "gruppe": kg.gruppe, "postfachId": kg.postfach_id },
        "eintraege": s.eintraege.values().collect::<Vec<_>>(),
    }))
}

/// New device: takes over the snapshot (before anything else writes sync items).
pub fn kopplung_uebernehmen(l: &mut Lauf<'_>, d: &Value) -> Ergebnis<()> {
    let kg = d.get("kontoGruppe");
    let (Some(gruppe), Some(postfach_id)) = (
        kg.and_then(|k| k.get("gruppe")).and_then(Value::as_str),
        kg.and_then(|k| k.get("postfachId")).and_then(Value::as_str),
    ) else {
        return Err(KlientFehler::kopplung(
            "Die Kopplung ist fehlgeschlagen. Bitte zeige einen neuen Code an.",
        ));
    };
    let s = Stand {
        konto_gruppe: Some(KontoGruppe {
            gruppe: gruppe.to_owned(),
            postfach_id: postfach_id.to_owned(),
            postfach: None,
        }),
        ..Stand::default()
    };
    abgleich::stand_schreiben(&l.e.tresor, &s)?;
    let eintraege = d
        .get("eintraege")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    eintraege_anwenden(l, &eintraege, false)
}

/// Creates the Konto-Gruppe (first paired device); returns it.
pub async fn sicherstellen(l: &mut Lauf<'_>) -> Ergebnis<KontoGruppe> {
    let mut s = abgleich::stand_lesen(&l.e.tresor)?;
    if let Some(kg) = s.konto_gruppe.clone().filter(|k| k.postfach.is_some()) {
        return Ok(kg);
    }
    let g = l.e.kern.gruppe_erstellen()?;
    let r = async {
        let p = l.e.kern.postfach(&g)?;
        konto::speichern(l.e)?;
        l.relais
            .anfrage(
                l.api,
                l.e,
                "gruppe_anlegen",
                json!({ "postfach": b64(&p.id), "token": b64(p.token.as_ref()), "epoche": p.epoche }),
            )
            .await?;
        Ok::<_, KlientFehler>(KontoGruppe {
            gruppe: b64(&g),
            postfach_id: b64(&p.id),
            postfach: Some(Gruppenpostfach {
                id: b64(&p.id),
                token: b64(p.token.as_ref()),
                epoche: p.epoche,
            }),
        })
    }
    .await;
    let kg = match r {
        Ok(kg) => kg,
        Err(f) => {
            let _ = l.e.kern.gruppe_loeschen(&g);
            konto::speichern(l.e)?;
            return Err(f);
        }
    };
    s.konto_gruppe = Some(kg.clone());
    abgleich::stand_schreiben(&l.e.tresor, &s)?;
    konto::speichern(l.e)?;
    Ok(kg)
}
