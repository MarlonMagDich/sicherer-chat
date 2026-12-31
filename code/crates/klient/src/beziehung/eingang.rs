//! Recipient side: inbox, requests, accept/decline, delete.

use super::*;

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
            // Never ack what the store may not have taken (full disk): it comes again instead.
            if !l.loeschbefehl {
                konto::speichern(l.e)?;
            }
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
    l.e.tresor.frei()?;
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
            if let Some((g, einladend)) =
                crate::gruppen::liste::welcome_annehmen(l.e, &r.welcome, &r.geheimnis, jetzt)?
            {
                let mut c = chat_laden(l, &g.gruppe)?;
                if let Some(wer) = einladend {
                    gruppenzeilen::beitritt_anwenden(l, &mut c, &wer)?;
                }
                kern_und_chat_sichern(l, &mut c, Some(&g))?;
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
        angefragt: false,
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
        angefragt: false,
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
