//! Report and block (port of `web/src/lib/melden.ts` and `konto.ts`, BA-14; BA-22).
//!
//! - Blocking puts the contact's account identity on a local list (`blockiert`) and deletes the
//!   contact like [`Klient::kontakt_loeschen`]; later contact requests from that identity are
//!   discarded unseen ([`ist_blockiert`], checked in `beziehung`).
//! - A report is the BA-14 JSON (`docs/protokoll.md`) of up to 20 chosen *received* messages
//!   (files by name only), sealed to the operator's X-Wing report key (envelope art 4) and sent
//!   with `POST /api/meldungen {daten}`. Only the operator can open it.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::api::b64;
use crate::fehler::{Ergebnis, KlientFehler};
use crate::netz::Methode;
use crate::tresor::Tresor;
use crate::{Klient, kontakte};

const DATENSATZ: &str = "blockiert";
/// Public report key of the operator (BA-14, `werkzeuge/meldestelle.mjs neu`), X-Wing, base64.
/// SHA-256: 6eb0559b2a2ae80a97bc853f8036fed2deab50158ce0dd81994b98356ebd5076.
const MELDESTELLE: &str = "2tdL40GTlpJrw7UQFxKHkRQ4cnzEhDw+W9BqXhNjegZC1jpgY3BMWcNmEwpR53tA0oE64gzDsBWiI9BtX0A8/CYKE7UPeKtl2vqOGQskUju6y9hL3WkRCGSaszaV0mzG38hkDWcxw6ZRIEi2jfFostA4R/Ez/dhiYVSrNLghssECaOoTojdEMJiSFHZYg2OFd4FRusycF8tgCkQfBryTmtO48gtwXksp6klLAsQa37WNawDIi6kYFjZfymW865w7/eZqH8Gfd1Ziq+AsQRIY3biw/CduDuIiday0N/WHQARs+PpA5NV0brVNWkiH4FGWM3Y19dxve+o4rZTLO2uxQalYqnO7RKM3xYaRfhwUqLB/WuU5rvWRtqSNysNJkjGREvIvM+anaMJvYKqJ17AVAbwiZElsoEnH4HdWXDJZe4p8mhJyPih7+MQRKSpea8GTHbhFpsdHeKY40IfDq5SR+tNO6RS6c9GtQVZdqLnJXqwACflnHVYiFnOEebN0e0RyujWYxldZpIE1jFyiKqJEi+kR3RFpBJNZ00Ky+Au2+/mgvjuLGEcimHMo+YmrXpxrezpC38IznbsdY1OKu4rDe7mzUqGcZDmIpNSC1dJ0cpQ/P9uDr9W21bFUyGJlHGUapJQ4MweIHTyp7TPGkTR9u7w14lULvqJ34sBkTGyRm8AY8Wp5FhCu4gtN7YHAsOCUt7g/FKceJWdRWMF6QLZz9DlAeXE71IQEdBBQayKHLgdbzFBLS+U216wlU1mbaGxJ37YGjnI0eXQn4eUPH3cEeplQjBQqi7WU7akYVwkFn+E988xetvNZF9xjRCpGgEDD3GE4gZgwdpZxHbJo+zs9/6GqAIexazQWW6tKs4XI5RBBPjOyjggR5dRh9/S37GJ6bWRUQCOC4nWj8bYbKLwQ0XJ1vVBI2kNxRCdYShVl8GGNPeoU3EHGU2zOj/aYyeAIYTieNtxhsxMeDQhX+9LJJ6qjnPIlTRvK6eV5YlxSKdl/h/p4hbWk/4CQeER4sQwFECQ8i0Meioyb5DiY9qOkQOFszip7JaAJLMJDwKCFaPOJhlUSniHDv+sMrLu6V5gOwJEGnAgbz9CWYMBgHqYti7AN8Ngo6qZ236F4BoKE6mGffUk7jJZ7NatoziJKIfhscFaVu7MagTifthyFAjiuhvJ3SpM3gmdQaRBlyWCeQiWV3GGscxMeekczzcVoqcpQINYaieWnJcelADQJR1GZPUaPrnUFcvAQVDptTQKp0oM6GXxUssJwZBiZvqqr/wRHkkqriwg80Xs+l/Y6SICBbnYwcbdwF4dx9sJEhSWutZNgMGl1luhJl0sJlNREOIUQOHGjGsLDlQhveLCnVqagHSV/4bEDgQGg6CJkC5bIOMwSkUlSK6TNKWtCJfqtL0ZtPqsOcKO2qfgewtOs/wN9X5xNrFRU2bwpJihMTbUYjkO8f8XF2Hkkf5EvbXNckLJrN6mm2aMCGtR9iELCqrMjrCNGXfkO7PjNuhEALIGBG1tXuKq/mBAmcwpb3zCKi4C8/cNwVVQIRnDnTFfPHyvCMI0MPOR5Qnd13QT4gNGfzHOxbOk+aMJpipGtq1dQnsyCtfyDZqjKJ/ngMc9GxF5gQA==";

pub const MAX_NACHRICHTEN: usize = 20;
pub const MAX_TEXT: usize = 2000;
pub const MAX_KOMMENTAR: usize = 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Blockiert {
    name: String,
    identitaet: String,
    seit: u64,
}

/// A blocked account in the settings list.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct BlockiertAnsicht {
    pub name: String,
    pub identitaet: String,
    pub seit_ms: u64,
}

/// Reason of a report (order and texts as in the web client).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Meldegrund {
    Spam,
    Belaestigung,
    Bedrohung,
    Illegal,
    Sonstiges,
}

impl Meldegrund {
    fn wert(self) -> &'static str {
        match self {
            Self::Spam => "spam",
            Self::Belaestigung => "belaestigung",
            Self::Bedrohung => "bedrohung",
            Self::Illegal => "illegal",
            Self::Sonstiges => "sonstiges",
        }
    }
}

/// All reasons in display order.
#[uniffi::export]
pub fn meldegruende() -> Vec<Meldegrund> {
    use Meldegrund::*;
    vec![Spam, Belaestigung, Bedrohung, Illegal, Sonstiges]
}

/// German label of a reason.
#[uniffi::export]
pub fn meldegrund_text(g: Meldegrund) -> String {
    match g {
        Meldegrund::Spam => "Spam oder Werbung",
        Meldegrund::Belaestigung => "Belästigung oder Beleidigung",
        Meldegrund::Bedrohung => "Bedrohung oder Gewalt",
        Meldegrund::Illegal => "Illegale Inhalte",
        Meldegrund::Sonstiges => "Etwas anderes",
    }
    .into()
}

fn lesen(t: &Tresor) -> Ergebnis<Vec<Blockiert>> {
    Ok(t.lesen_json::<Vec<Blockiert>>(DATENSATZ)?
        .unwrap_or_default())
}

/// Whether contact requests from `identitaet` (base64url) are discarded.
pub fn blockierte_identitaeten(t: &Tresor) -> Ergebnis<Vec<String>> {
    Ok(lesen(t)?.into_iter().map(|b| b.identitaet).collect())
}

pub fn ist_blockiert(t: &Tresor, identitaet: &str) -> Ergebnis<bool> {
    Ok(lesen(t)?.iter().any(|b| b.identitaet == identitaet))
}

fn jetzt_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn kuerzen(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

#[uniffi::export(async_runtime = "tokio")]
impl Klient {
    /// Blocks the contact of 1:1 chat `gruppe`: on the local list, then deleted.
    pub async fn kontakt_blockieren(&self, gruppe: String) -> Ergebnis<()> {
        {
            let e = self.offen().await?;
            let k =
                kontakte::zu_gruppe(&e.tresor, &gruppe)?.ok_or_else(kontakte::nicht_gefunden)?;
            let mut liste: Vec<Blockiert> = lesen(&e.tresor)?
                .into_iter()
                .filter(|b| b.identitaet != k.identitaet)
                .collect();
            liste.push(Blockiert {
                name: k.name,
                identitaet: k.identitaet,
                seit: jetzt_ms(),
            });
            e.tresor.schreiben_json(DATENSATZ, &liste)?;
        }
        self.kontakt_loeschen(gruppe).await
    }

    /// Blocked accounts, oldest first.
    pub async fn blockierte(&self) -> Ergebnis<Vec<BlockiertAnsicht>> {
        let e = self.offen().await?;
        Ok(lesen(&e.tresor)?
            .into_iter()
            .map(|b| BlockiertAnsicht {
                name: b.name,
                identitaet: b.identitaet,
                seit_ms: b.seit,
            })
            .collect())
    }

    /// Unblocks `identitaet`; you can add each other again afterwards.
    pub async fn blockierung_aufheben(&self, identitaet: String) -> Ergebnis<()> {
        let e = self.offen().await?;
        let liste: Vec<Blockiert> = lesen(&e.tresor)?
            .into_iter()
            .filter(|b| b.identitaet != identitaet)
            .collect();
        e.tresor.schreiben_json(DATENSATZ, &liste)
    }

    /// Reports the received messages `nachrichten` (ids, ≤ 20) of chat `gruppe` to the operator.
    pub async fn nachrichten_melden(
        &self,
        gruppe: String,
        nachrichten: Vec<String>,
        grund: Meldegrund,
        kommentar: String,
    ) -> Ergebnis<()> {
        if nachrichten.len() > MAX_NACHRICHTEN {
            return Err(KlientFehler::eingabe(
                "Du kannst höchstens 20 Nachrichten melden.",
            ));
        }
        let mut e = self.offen().await?;
        let melder = e.daten.name.clone();
        let kontakt = kontakte::zu_gruppe(&e.tresor, &gruppe)?;
        let chat = e
            .tresor
            .lesen_json::<crate::nachrichten::inhalt::Chat>(
                &crate::nachrichten::inhalt::chat_name(&gruppe),
            )?
            .ok_or_else(|| KlientFehler::eingabe("Wähle mindestens eine Nachricht aus."))?;
        let mut gemeldet: Vec<(String, String)> = Vec::new();
        let mut liste = Vec::new();
        for n in chat
            .nachrichten
            .iter()
            .filter(|n| !n.eigen && !n.ist_gruppenzeile() && nachrichten.contains(&n.id))
        {
            let (von, identitaet) = match &kontakt {
                Some(k) => (k.name.clone(), k.identitaet.clone()),
                None => (
                    n.absender.clone().unwrap_or_else(|| "?".into()),
                    n.absender_identitaet.clone().unwrap_or_default(),
                ),
            };
            if !gemeldet.iter().any(|(i, _)| *i == identitaet) {
                gemeldet.push((identitaet, von.clone()));
            }
            let mut eintrag =
                json!({ "von": von, "zeit": n.zeit, "text": kuerzen(&n.text, MAX_TEXT) });
            if let Some(d) = &n.datei {
                eintrag["datei"] =
                    json!(format!("{} ({}, Inhalt nicht mitgeschickt)", d.name, d.typ));
            }
            liste.push(eintrag);
        }
        if liste.is_empty() {
            return Err(KlientFehler::eingabe(
                "Wähle mindestens eine Nachricht aus.",
            ));
        }
        let meldung = json!({
            "v": 1,
            "melder": melder,
            "gemeldet": gemeldet.iter().map(|(i, n)| json!({ "name": n, "identitaet": i })).collect::<Vec<_>>(),
            "chat": if kontakt.is_some() { "kontakt" } else { "gruppe" },
            "grund": grund.wert(),
            "kommentar": kuerzen(kommentar.trim(), MAX_KOMMENTAR),
            "nachrichten": liste,
            "zeit": jetzt_ms(),
        });
        let schluessel =
            base64::Engine::decode(&base64::engine::general_purpose::STANDARD, MELDESTELLE)
                .map_err(|_| KlientFehler::intern("meldestelle"))?;
        let nutzlast = serde_json::to_vec(&meldung).map_err(|_| KlientFehler::intern("json"))?;
        let umschlag = e.kern.meldung_verschliessen(&schluessel, &nutzlast)?;
        self.api
            .mit(
                &mut e,
                Methode::Post,
                "/api/meldungen",
                Some(&json!({ "daten": b64(&umschlag) })),
            )
            .await
            .map_err(|f| {
                if matches!(f, KlientFehler::Server { .. }) {
                    KlientFehler::eingabe(
                        "Die Meldung konnte nicht gesendet werden. Bitte versuche es noch einmal.",
                    )
                } else {
                    f
                }
            })?;
        Ok(())
    }
}
