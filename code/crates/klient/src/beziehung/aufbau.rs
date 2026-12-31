//! Initiator side: own QR, key packages, group setup.

use super::*;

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
    /// Expected account identity (TLS) of a group member (AE-28); any other key from the server
    /// → abort with a warning, nothing sent.
    pub identitaet: Option<Vec<u8>>,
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
            return Err(fehler(if o.identitaet.is_some() {
                "Dieses Konto gibt es nicht mehr."
            } else {
                "Diesen Benutzernamen gibt es nicht."
            }));
        }
        r => r?,
    };
    let infos = geraete
        .iter()
        .map(|g| e.kern.paket_info(&g.paket))
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(soll) = &o.identitaet {
        if infos.is_empty() {
            return Err(fehler(&format!(
                "{name} hat gerade kein erreichbares Gerät."
            )));
        }
        if infos.iter().any(|i| i.identitaet != *soll) {
            return Err(fehler(&format!(
                "Achtung: Der Server nennt für {name} andere Schlüssel als die Gruppe. Die Anfrage wurde nicht gesendet."
            )));
        }
    }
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
                    json!({ "ziel": "geraet", "postfach": b64(&g.postfach), "daten": daten, "still": true }),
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
        angefragt: weg == Weg::Name,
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
        identitaet: None,
        aus_foto,
    };
    aufbauen(api, relais, e, &q.name, Weg::Qr, o).await
}
