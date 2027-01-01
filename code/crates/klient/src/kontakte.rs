//! Local contact store (port of `web/src/lib/kontakte.ts`; R-03, R-04, R-10): the contact list
//! lives only on the devices, as record `kontakte` in the store. Each contact is a 2-member MLS
//! group.
//!
//! States (R-04): `unverifiziert → verifiziert` (QR in person or safety number compared); any
//! state → `schluessel_geaendert` when a leaf shows a different account identity. The chat is
//! paused in `schluessel_geaendert` until the user acknowledges („Bestätigen“); afterwards the
//! contact is `unverifiziert` again, so a verified contact has to be re-verified.

use serde::{Deserialize, Serialize};
use sha2::Digest;

use crate::api::{aus_b64, b64};
use crate::fehler::{Ergebnis, KlientFehler};
use crate::tresor::Tresor;

const DATENSATZ: &str = "kontakte";
const SICHERHEITS_PRAEFIX: &str = "sicherer-chat:sicherheitsnummer:";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum Kontaktzustand {
    Unverifiziert,
    Verifiziert,
    SchluesselGeaendert,
}

/// How the contact was added.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum Weg {
    Qr,
    Name,
    Code,
}

/// Group mailbox (server id stable for the group's lifetime; token of the current epoch).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gruppenpostfach {
    pub id: String,
    pub token: String,
    pub epoche: u64,
}

/// A contact device: id and Ed25519 leaf key from its co-signed credential (base64url).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KontaktGeraet {
    pub id: String,
    pub schluessel: String,
}

impl KontaktGeraet {
    pub fn von(m: &kern::sitzung::Mitglied) -> Self {
        Self {
            id: b64(&m.geraet_id),
            schluessel: b64(&m.geraet_schluessel),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kontakt {
    pub name: String,
    /// Account identity (TLS `KontoIdentitaet`), base64url.
    pub identitaet: String,
    pub zustand: Kontaktzustand,
    /// While `schluessel_geaendert`: the new identity seen in the group, and the state before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub neue_identitaet: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vorher: Option<Kontaktzustand>,
    /// MLS group id (32 random bytes), base64url – also the contact's key.
    pub gruppe: String,
    pub postfach: Gruppenpostfach,
    /// Devices of the contact seen in the group, all co-signed by `identitaet`.
    pub geraete: Vec<KontaktGeraet>,
    pub weg: Weg,
    /// Milliseconds since the Unix epoch.
    pub angelegt: u64,
    /// The contact's account added a device since the user last looked (BA-21 T05): the UI shows
    /// „hat ein neues Gerät hinzugefügt“ until [`Klient::neues_geraet_gesehen`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub neues_geraet: bool,
    /// Own request by name and nothing received from the other side yet (AE-28): „Angefragt“.
    /// A declined request stays that way, the requester is not told.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub angefragt: bool,
}

/// Contact as shown in the UI.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct KontaktAnsicht {
    pub name: String,
    /// Contact id (MLS group id, base64url).
    pub gruppe: String,
    pub zustand: Kontaktzustand,
    pub weg: Weg,
    pub angelegt_ms: u64,
    /// Sending and showing new messages is paused (unacknowledged key change).
    pub pausiert: bool,
    pub geraete: u32,
    /// The contact added a device (notice until seen, BA-21).
    pub neues_geraet: bool,
}

impl From<&Kontakt> for KontaktAnsicht {
    fn from(k: &Kontakt) -> Self {
        Self {
            name: k.name.clone(),
            gruppe: k.gruppe.clone(),
            zustand: k.zustand,
            weg: k.weg,
            angelegt_ms: k.angelegt,
            pausiert: pausiert(k),
            geraete: k.geraete.len() as u32,
            neues_geraet: k.neues_geraet,
        }
    }
}

// ---- state machine (pure) ----

/// In-person QR or compared safety number. Not allowed while a key change is unacknowledged.
pub fn verifizieren(k: Kontakt) -> Ergebnis<Kontakt> {
    if k.zustand == Kontaktzustand::SchluesselGeaendert {
        return Err(KlientFehler::eingabe(
            "Bitte bestätige zuerst die Schlüsseländerung.",
        ));
    }
    Ok(Kontakt {
        zustand: Kontaktzustand::Verifiziert,
        ..k
    })
}

/// A leaf with another account identity appeared: pause the chat.
pub fn schluessel_geaendert(k: Kontakt, neue_identitaet: String) -> Kontakt {
    if k.zustand == Kontaktzustand::SchluesselGeaendert {
        return Kontakt {
            neue_identitaet: Some(neue_identitaet),
            ..k
        };
    }
    Kontakt {
        vorher: Some(k.zustand),
        zustand: Kontaktzustand::SchluesselGeaendert,
        neue_identitaet: Some(neue_identitaet),
        ..k
    }
}

/// „Bestätigen“: adopt the new identity; the contact is unverified again.
pub fn bestaetigen(k: Kontakt) -> Kontakt {
    match (&k.zustand, &k.neue_identitaet) {
        (Kontaktzustand::SchluesselGeaendert, Some(neu)) => Kontakt {
            identitaet: neu.clone(),
            zustand: Kontaktzustand::Unverifiziert,
            neue_identitaet: None,
            vorher: None,
            geraete: Vec::new(),
            ..k
        },
        _ => k,
    }
}

pub fn pausiert(k: &Kontakt) -> bool {
    k.zustand == Kontaktzustand::SchluesselGeaendert
}

// ---- store ----

#[derive(Serialize, Deserialize)]
struct Datensatz {
    v: u8,
    kontakte: Vec<Kontakt>,
}

/// All contacts, sorted by name.
pub fn alle(t: &Tresor) -> Ergebnis<Vec<Kontakt>> {
    let mut l = t
        .lesen_json::<Datensatz>(DATENSATZ)?
        .map(|d| d.kontakte)
        .unwrap_or_default();
    l.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(l)
}

fn sichern(t: &Tresor, kontakte: Vec<Kontakt>) -> Ergebnis<()> {
    t.schreiben_json(DATENSATZ, &Datensatz { v: 1, kontakte })
}

pub fn zu_gruppe(t: &Tresor, gruppe: &str) -> Ergebnis<Option<Kontakt>> {
    Ok(alle(t)?.into_iter().find(|k| k.gruppe == gruppe))
}

pub fn zu_name(t: &Tresor, name: &str) -> Ergebnis<Option<Kontakt>> {
    Ok(alle(t)?.into_iter().find(|k| k.name == name))
}

/// Adds or replaces (same group) a contact.
pub fn speichern(t: &Tresor, k: Kontakt) -> Ergebnis<Kontakt> {
    let mut l = alle(t)?;
    match l.iter_mut().find(|x| x.gruppe == k.gruppe) {
        Some(x) => *x = k.clone(),
        None => l.push(k.clone()),
    }
    sichern(t, l)?;
    Ok(k)
}

pub fn entfernen(t: &Tresor, gruppe: &str) -> Ergebnis<()> {
    let mut l = alle(t)?;
    l.retain(|k| k.gruppe != gruppe);
    sichern(t, l)
}

pub fn nicht_gefunden() -> KlientFehler {
    KlientFehler::eingabe("Diesen Kontakt gibt es nicht mehr.")
}

/// Local search by name only (no server lookup).
pub fn suchen(t: &Tresor, text: &str) -> Ergebnis<Vec<Kontakt>> {
    let s = text.trim().to_lowercase();
    Ok(alle(t)?
        .into_iter()
        .filter(|k| s.is_empty() || k.name.to_lowercase().contains(&s))
        .collect())
}

// ---- identity fingerprint and safety-number QR ----

/// First 16 bytes of SHA-256 over the encoded account identity.
pub fn fingerabdruck(identitaet: &[u8]) -> [u8; 16] {
    let h = sha2::Sha256::digest(identitaet);
    let mut f = [0u8; 16];
    f.copy_from_slice(&h[..16]);
    f
}

/// Safety number as shown: 12 blocks of 5 digits and the QR text.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SicherheitsnummerAnsicht {
    pub bloecke: Vec<String>,
    /// QR text: payload plus the shower's fingerprint, so a screenshot of the own QR is
    /// recognised and does not verify (PC-03).
    pub qr: String,
}

/// Result of scanning the contact's safety-number QR.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum QrPruefung {
    /// Matches: the contact is verified now.
    Passt,
    /// The own QR (screenshot or mirror).
    Eigener,
    /// Different number or another account.
    Falsch,
    /// Not a safety-number QR.
    Unbekannt,
}

pub fn sicherheits_qr(qr: &[u8], von: &[u8; 16]) -> String {
    format!("{SICHERHEITS_PRAEFIX}{}:{}", b64(qr), b64(von))
}

/// Compares a scanned QR text with the own safety number `nummer` (65-byte payload).
pub fn sicherheits_qr_pruefen(
    text: &str,
    nummer: &[u8],
    eigen: &[u8; 16],
    kontakt: &[u8; 16],
) -> QrPruefung {
    let Some(rest) = text.trim().strip_prefix(SICHERHEITS_PRAEFIX) else {
        return QrPruefung::Unbekannt;
    };
    let teile: Vec<&str> = rest.split(':').collect();
    let qr = match aus_b64(teile[0]) {
        Ok(q) if q.len() == kern::sicherheitsnummer::QR_LAENGE && q[0] == 1 => q,
        _ => return QrPruefung::Unbekannt,
    };
    let von = match teile.as_slice() {
        [_] => None,
        [_, v] => match aus_b64(v) {
            Ok(v) if v.len() == 16 => Some(v),
            _ => return QrPruefung::Unbekannt,
        },
        _ => return QrPruefung::Unbekannt,
    };
    if von.as_deref() == Some(eigen.as_slice()) {
        return QrPruefung::Eigener;
    }
    if qr != nummer {
        return QrPruefung::Falsch;
    }
    match von {
        None => QrPruefung::Passt,
        Some(v) if v == kontakt => QrPruefung::Passt,
        Some(_) => QrPruefung::Falsch,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kontakt() -> Kontakt {
        Kontakt {
            name: "bert".into(),
            identitaet: "alt".into(),
            zustand: Kontaktzustand::Verifiziert,
            neue_identitaet: None,
            vorher: None,
            gruppe: "g".into(),
            postfach: Gruppenpostfach {
                id: "p".into(),
                token: "t".into(),
                epoche: 1,
            },
            geraete: vec![KontaktGeraet {
                id: "d".into(),
                schluessel: "s".into(),
            }],
            weg: Weg::Qr,
            angelegt: 0,
            neues_geraet: false,
            angefragt: false,
        }
    }

    #[test]
    fn zustaende() {
        let k = schluessel_geaendert(kontakt(), "neu".into());
        assert!(pausiert(&k));
        assert_eq!(k.vorher, Some(Kontaktzustand::Verifiziert));
        assert!(verifizieren(k.clone()).is_err());
        let k2 = schluessel_geaendert(k.clone(), "neuer".into());
        assert_eq!(k2.vorher, Some(Kontaktzustand::Verifiziert));
        let b = bestaetigen(k2);
        assert_eq!(b.zustand, Kontaktzustand::Unverifiziert);
        assert_eq!(b.identitaet, "neuer");
        assert!(b.geraete.is_empty() && b.neue_identitaet.is_none());
        assert_eq!(
            verifizieren(b).unwrap().zustand,
            Kontaktzustand::Verifiziert
        );
        assert_eq!(bestaetigen(kontakt()), kontakt());
    }

    #[test]
    fn sicherheits_qr_faelle() {
        let nummer = [[1u8].as_slice(), &[9u8; 64]].concat();
        let (eigen, fremd) = ([1u8; 16], [2u8; 16]);
        let vom_kontakt = sicherheits_qr(&nummer, &fremd);
        assert_eq!(
            sicherheits_qr_pruefen(&vom_kontakt, &nummer, &eigen, &fremd),
            QrPruefung::Passt
        );
        assert_eq!(
            sicherheits_qr_pruefen(&sicherheits_qr(&nummer, &eigen), &nummer, &eigen, &fremd),
            QrPruefung::Eigener
        );
        assert_eq!(
            sicherheits_qr_pruefen(&sicherheits_qr(&nummer, &[3; 16]), &nummer, &eigen, &fremd),
            QrPruefung::Falsch
        );
        let anders = [[1u8].as_slice(), &[8u8; 64]].concat();
        assert_eq!(
            sicherheits_qr_pruefen(&vom_kontakt, &anders, &eigen, &fremd),
            QrPruefung::Falsch
        );
        assert_eq!(
            sicherheits_qr_pruefen("hallo", &nummer, &eigen, &fremd),
            QrPruefung::Unbekannt
        );
        // Old QR without fingerprint still matches.
        let alt = format!("{SICHERHEITS_PRAEFIX}{}", b64(&nummer));
        assert_eq!(
            sicherheits_qr_pruefen(&alt, &nummer, &eigen, &fremd),
            QrPruefung::Passt
        );
    }
}

// ---- UniFFI surface ----

use std::sync::Arc;

use crate::Klient;
use crate::beziehung::{self, AnfrageAnsicht};
use crate::mitgliedsstand::Mitgliedsstand;

fn ansichten(l: &[Kontakt]) -> Vec<KontaktAnsicht> {
    l.iter().map(KontaktAnsicht::from).collect()
}

#[uniffi::export(async_runtime = "tokio")]
impl Klient {
    /// All contacts, sorted by name.
    pub async fn kontakte(&self) -> Ergebnis<Vec<KontaktAnsicht>> {
        if self.ist_attrappe() {
            return Ok(Vec::new());
        }
        Ok(ansichten(&alle(&self.offen().await?.tresor)?))
    }

    /// Local search by name (no server lookup).
    pub async fn kontakte_suchen(&self, text: String) -> Ergebnis<Vec<KontaktAnsicht>> {
        Ok(ansichten(&suchen(&self.offen().await?.tresor, &text)?))
    }

    /// Own in-person QR (fresh one-time secret, valid 15 minutes).
    pub async fn eigener_kontakt_qr(&self) -> Ergebnis<String> {
        beziehung::eigener_qr(&*self.offen().await?)
    }

    /// Scanned in-person QR; `aus_foto` when it was read from a photo or screenshot.
    pub async fn kontakt_qr_scannen(
        &self,
        text: String,
        aus_foto: bool,
    ) -> Ergebnis<KontaktAnsicht> {
        let mut o = self.offen().await?;
        let k = beziehung::qr_scannen(&self.api, &self.relais, &mut o, &text, aus_foto).await?;
        self.abgleich_mit(&mut o).await;
        self.kontakte_geaendert();
        drop(o);
        self.quittungen_neue_chats().await;
        Ok((&k).into())
    }

    /// Contact request by exact username (lands under „Anfragen“ on the other side).
    pub async fn kontakt_anfragen(&self, name: String) -> Ergebnis<KontaktAnsicht> {
        let o = self.offen().await?;
        let name = name.trim().to_lowercase();
        self.anfrage_senden(o, &name, beziehung::Aufbau::default())
            .await
    }

    /// Contact request to the member `identitaet` of `gruppe` (AE-28), only to exactly the
    /// identity shown there. Neither the group nor its members learn of it; the contact is
    /// unverified like any request by name.
    pub async fn mitglied_anfragen(
        &self,
        gruppe: String,
        identitaet: String,
    ) -> Ergebnis<KontaktAnsicht> {
        let o = self.offen().await?;
        let g = crate::gruppen::liste::zu_gruppe(&o.tresor, &gruppe)?
            .ok_or_else(|| KlientFehler::eingabe("Gruppe nicht gefunden."))?;
        let m = g
            .mitglieder
            .iter()
            .find(|m| m.identitaet == identitaet)
            .ok_or_else(|| KlientFehler::eingabe("Dieses Mitglied ist nicht in der Gruppe."))?;
        let name = &m.name;
        let grund = match crate::mitgliedsstand::Lage::laden(&o)?.von(m) {
            Mitgliedsstand::Keiner => None,
            Mitgliedsstand::Selbst => Some("Das bist du selbst.".to_owned()),
            Mitgliedsstand::Blockiert => Some(format!(
                "Du hast {name} blockiert. Hebe zuerst die Blockierung auf."
            )),
            Mitgliedsstand::Kontakt { .. } => Some(format!("{name} ist schon ein Kontakt.")),
            Mitgliedsstand::Angefragt { .. } => Some(format!("Du hast {name} schon angefragt.")),
            Mitgliedsstand::FragtAn { .. } => Some(format!(
                "{name} hat dich schon angefragt. Nimm die Anfrage an."
            )),
            Mitgliedsstand::Namensgleich => Some(format!(
                "Du hast schon einen anderen Kontakt mit dem Namen {name}."
            )),
        };
        if let Some(text) = grund {
            return Err(KlientFehler::eingabe(&text));
        }
        let aufbau = beziehung::Aufbau {
            identitaet: Some(aus_b64(&identitaet)?),
            ..Default::default()
        };
        self.anfrage_senden(o, name, aufbau).await
    }

    /// New contact invite code (24 h, single use).
    pub async fn kontaktcode_erstellen(&self) -> Ergebnis<String> {
        beziehung::code_erstellen(&self.api, &mut *self.offen().await?).await
    }

    pub async fn kontaktcode_einloesen(&self, code: String) -> Ergebnis<KontaktAnsicht> {
        let mut o = self.offen().await?;
        let k = beziehung::code_einloesen(&self.api, &self.relais, &mut o, &code).await?;
        self.abgleich_mit(&mut o).await;
        self.kontakte_geaendert();
        drop(o);
        self.quittungen_neue_chats().await;
        Ok((&k).into())
    }

    /// Fetches device inbox and contact requests; returns new contacts.
    pub async fn eingang_abholen(&self) -> Ergebnis<Vec<KontaktAnsicht>> {
        if self.ist_attrappe() {
            return Ok(Vec::new());
        }
        let chats =
            crate::nachrichten::mit_lauf!(self, l, crate::nachrichten::teilnahme::alle_chats(l.e))?;
        let neu = crate::nachrichten::mit_lauf!(self, l, {
            let vorher = beziehung::anfragen(l.e)?.len();
            let neu = beziehung::eingang_abholen(&mut l).await?;
            if !neu.is_empty() || beziehung::anfragen(l.e)?.len() != vorher {
                l.kontakte_geaendert = true;
            }
            crate::kontogruppe::abgleichen(&mut l)?;
            Ok::<_, crate::KlientFehler>(neu)
        });
        // Also after an error: a chat joined before it is not new to the next scan any more.
        self.beigetretene_abonnieren(&chats).await?;
        let neu = neu?;
        if !neu.is_empty() {
            self.quittungen_neue_chats().await;
        }
        Ok(ansichten(&neu))
    }

    /// Pending contact requests.
    pub async fn anfragen(&self) -> Ergebnis<Vec<AnfrageAnsicht>> {
        if self.ist_attrappe() {
            return Ok(Vec::new());
        }
        let o = self.offen().await?;
        Ok(beziehung::anfragen(&o)?
            .into_iter()
            .map(|a| AnfrageAnsicht {
                gruppe: a.gruppe,
                name: a.name,
                eingegangen_ms: a.eingegangen,
            })
            .collect())
    }

    pub async fn anfrage_annehmen(&self, gruppe: String) -> Ergebnis<KontaktAnsicht> {
        let mut o = self.offen().await?;
        let k = beziehung::annehmen(&mut o, &gruppe)?;
        self.abgleich_mit(&mut o).await;
        self.kontakte_geaendert();
        drop(o);
        // The announcement tells the other side at once that its request was accepted (D-47).
        self.quittungen_neue_chats().await;
        Ok((&k).into())
    }

    pub async fn anfrage_ablehnen(&self, gruppe: String) -> Ergebnis<()> {
        beziehung::ablehnen(&mut *self.offen().await?, &gruppe)?;
        self.kontakte_geaendert();
        Ok(())
    }

    /// Deletes a contact (group mailbox on the server, MLS state, contact).
    pub async fn kontakt_loeschen(&self, gruppe: String) -> Ergebnis<()> {
        crate::nachrichten::mit_lauf!(self, l, {
            beziehung::kontakt_loeschen(l.api, l.relais, l.e, &gruppe).await?;
            crate::nachrichten::chat_entfernen(&mut l, &gruppe)?;
            // The other own devices delete it too (sync item).
            crate::kontogruppe::eintrag_setzen(
                &mut l,
                &format!("kontakt:{gruppe}"),
                serde_json::Value::Null,
            )?;
            l.kontakte_geaendert = true;
            Ok(())
        })
    }

    /// Safety number with a contact (blocks and QR text).
    pub async fn sicherheitsnummer(&self, gruppe: String) -> Ergebnis<SicherheitsnummerAnsicht> {
        let o = self.offen().await?;
        let k = zu_gruppe(&o.tresor, &gruppe)?.ok_or_else(nicht_gefunden)?;
        let s = o.kern.sicherheitsnummer(&aus_b64(&k.identitaet)?)?;
        let eigen = fingerabdruck(&o.kern.identitaet()?);
        Ok(SicherheitsnummerAnsicht {
            bloecke: s.bloecke().into_iter().map(str::to_owned).collect(),
            qr: sicherheits_qr(&s.qr, &eigen),
        })
    }

    /// Scanned safety-number QR of the contact; `Passt` marks the contact verified.
    pub async fn sicherheitsnummer_scannen(
        &self,
        gruppe: String,
        text: String,
    ) -> Ergebnis<QrPruefung> {
        let o = self.offen().await?;
        let k = zu_gruppe(&o.tresor, &gruppe)?.ok_or_else(nicht_gefunden)?;
        let identitaet = aus_b64(&k.identitaet)?;
        let s = o.kern.sicherheitsnummer(&identitaet)?;
        let eigen = fingerabdruck(&o.kern.identitaet()?);
        let r = sicherheits_qr_pruefen(&text, &s.qr, &eigen, &fingerabdruck(&identitaet));
        if r == QrPruefung::Passt {
            speichern(&o.tresor, verifizieren(k)?)?;
            self.kontakte_geaendert();
        }
        Ok(r)
    }

    /// „Nummern stimmen überein“ after comparing the digits.
    pub async fn als_verifiziert_markieren(&self, gruppe: String) -> Ergebnis<KontaktAnsicht> {
        let mut o = self.offen().await?;
        let k = zu_gruppe(&o.tresor, &gruppe)?.ok_or_else(nicht_gefunden)?;
        let k = speichern(&o.tresor, verifizieren(k)?)?;
        self.abgleich_mit(&mut o).await;
        self.kontakte_geaendert();
        Ok((&k).into())
    }

    /// Key change check of all contacts; returns them.
    pub async fn schluessel_pruefen(&self) -> Ergebnis<Vec<KontaktAnsicht>> {
        let mut o = self.offen().await?;
        let mut aus = Vec::new();
        for k in alle(&o.tresor)? {
            aus.push(crate::schluesselwechsel::pruefen(&mut o, k.clone()).unwrap_or(k));
        }
        Ok(ansichten(&aus))
    }

    /// „Bestätigen“ of a key change: adopt the new keys; the contact is unverified again.
    pub async fn schluesselwechsel_bestaetigen(&self, gruppe: String) -> Ergebnis<KontaktAnsicht> {
        let mut o = self.offen().await?;
        let k = zu_gruppe(&o.tresor, &gruppe)?.ok_or_else(nicht_gefunden)?;
        let k = speichern(&o.tresor, bestaetigen(k))?;
        let k = crate::schluesselwechsel::pruefen(&mut o, k)?;
        self.abgleich_mit(&mut o).await;
        self.kontakte_geaendert();
        Ok((&k).into())
    }

    /// The user saw the notice „hat ein neues Gerät hinzugefügt“ of contact `gruppe`.
    pub async fn neues_geraet_gesehen(&self, gruppe: String) -> Ergebnis<KontaktAnsicht> {
        let o = self.offen().await?;
        let mut k = zu_gruppe(&o.tresor, &gruppe)?.ok_or_else(nicht_gefunden)?;
        if k.neues_geraet {
            k.neues_geraet = false;
            k = speichern(&o.tresor, k)?;
            self.kontakte_geaendert();
        }
        Ok((&k).into())
    }
}

impl Klient {
    /// Sends a request by name and announces the receipt setting into the new chat.
    async fn anfrage_senden(
        &self,
        mut o: tokio::sync::MappedMutexGuard<'_, crate::sperre::Entsperrt>,
        name: &str,
        aufbau: beziehung::Aufbau,
    ) -> Ergebnis<KontaktAnsicht> {
        let k =
            beziehung::aufbauen(&self.api, &self.relais, &mut o, name, Weg::Name, aufbau).await?;
        self.abgleich_mit(&mut o).await;
        self.kontakte_geaendert();
        drop(o);
        self.quittungen_neue_chats().await;
        Ok((&k).into())
    }

    /// Queues changed sync items (contacts) and sends them to the own other devices.
    pub(crate) async fn abgleich_mit(&self, e: &mut crate::sperre::Entsperrt) {
        let v = self.versatz.load(std::sync::atomic::Ordering::Relaxed);
        let mut l = crate::nachrichten::Lauf::neu(&self.api, &self.relais, e, v);
        let _ = crate::kontogruppe::abgleichen(&mut l);
        let _ = l.abschliessen().await;
    }

    pub(crate) fn kontakte_geaendert(&self) {
        if let Some(b) = &self.beobachter {
            let b: Arc<dyn crate::Beobachter> = Arc::clone(b);
            b.kontakte_geaendert();
        }
    }
}
