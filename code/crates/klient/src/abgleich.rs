//! Sync items between the own devices (port of `web/src/lib/abgleich.ts`; BA-09, R-11). Every
//! device keeps the same map of items; changes travel end to end through the „Konto-Gruppe“ (an
//! MLS group of only the own devices, `kontogruppe.rs`) and, for a newly paired device, inside
//! the sealed pairing package.
//!
//! Item keys and values (`null` = deleted):
//! - `kontakt:<group id>` → `{name, identitaet, zustand, weg, angelegt, postfach}` – also the
//!   permission for an own device's Welcome to it
//! - `gruppe:<group id>` → `{postfach, angelegt}`
//! - `einstellungen` → `{selbstloeschen}` (the self-destruct default)
//! - `geraet:<MLS device id>` → `{name}` (device names; the server knows none)
//! - `stumm:<chat id>` → `{an: true}` (BA-30, R-33: chat muted; unmuted = `null`)
//! - `quittungen` → `{an}` and `quittungen:<chat id>` → `{an}` (BA-33, AE-23: read receipts
//!   global / per chat; per chat `null` = follow the global switch)
//! - `geoeffnet:<group id>:<message id>` → `{zeit}` (BA-19, AE-04: a one-time message was opened
//!   on one own device; the others delete it too)
//!
//! Conflict rule: last writer wins per item – later `z` (ms), then the larger device id `g`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::kontakte::{Gruppenpostfach, Kontakt, Kontaktzustand, Weg};
use crate::selbstloeschen::{Regel, regel_lesen};

pub const STAND: &str = "abgleich";
pub const MAX_WARTEND: usize = 500;
/// Unmatched own-device Welcomes are dropped after 4 days (the server keeps no item longer).
pub const WARTEND_MS: u64 = 4 * 24 * 3_600_000;
const MAX_SCHLUESSEL: usize = 120;
pub const MAX_GERAETENAME: usize = 40;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Eintrag {
    /// Key.
    pub s: String,
    /// Time of the change (ms).
    pub z: u64,
    /// MLS device id of the writer (base64url).
    pub g: String,
    /// Value; `null` = deleted.
    pub w: Value,
}

/// The Konto-Gruppe: id and mailbox id; `postfach` once this device is a member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KontoGruppe {
    pub gruppe: String,
    pub postfach_id: String,
    #[serde(default)]
    pub postfach: Option<Gruppenpostfach>,
}

/// Own-device Welcome whose item has not arrived yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wartend {
    pub postfach: String,
    pub welcome: String,
    pub zeit: u64,
}

/// Locally stored sync state (store record `abgleich`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Stand {
    #[serde(default)]
    pub konto_gruppe: Option<KontoGruppe>,
    #[serde(default)]
    pub eintraege: BTreeMap<String, Eintrag>,
    #[serde(default)]
    pub wartend: Vec<Wartend>,
    /// Sync messages (wire JSON) not yet deposited in the Konto-Gruppe.
    #[serde(default)]
    pub ausgang: Vec<Value>,
}

pub fn stand_lesen(t: &crate::tresor::Tresor) -> crate::Ergebnis<Stand> {
    Ok(t.lesen_json(STAND)?.unwrap_or_default())
}

pub fn stand_schreiben(t: &crate::tresor::Tresor, s: &Stand) -> crate::Ergebnis<()> {
    t.schreiben_json(STAND, s)
}

/// True if `neu` beats `alt` (last writer wins).
pub fn neuer(neu: &Eintrag, alt: Option<&Eintrag>) -> bool {
    alt.is_none_or(|a| neu.z > a.z || (neu.z == a.z && neu.g > a.g))
}

/// Merges received items; returns the ones that won (to be applied).
pub fn zusammenfuehren(s: &mut Stand, liste: &[Value]) -> Vec<Eintrag> {
    let mut gewonnen = Vec::new();
    for x in liste {
        let Some(e) = eintrag_lesen(x) else { continue };
        if !neuer(&e, s.eintraege.get(&e.s)) {
            continue;
        }
        s.eintraege.insert(e.s.clone(), e.clone());
        gewonnen.push(e);
    }
    gewonnen
}

/// Sets an own value; returns the new item, or `None` if the value is unchanged.
pub fn setzen(
    s: &mut Stand,
    schluessel: &str,
    wert: Value,
    geraet: &str,
    jetzt: u64,
) -> Option<Eintrag> {
    let alt = s.eintraege.get(schluessel);
    if alt.is_some_and(|a| a.w == wert) {
        return None;
    }
    let z = jetzt.max(alt.map_or(0, |a| a.z + 1));
    let e = Eintrag {
        s: schluessel.to_owned(),
        z,
        g: geraet.to_owned(),
        w: wert,
    };
    s.eintraege.insert(schluessel.to_owned(), e.clone());
    Some(e)
}

pub fn eintrag_lesen(x: &Value) -> Option<Eintrag> {
    let s = x.get("s")?.as_str().filter(|s| s.len() <= MAX_SCHLUESSEL)?;
    let z = x
        .get("z")?
        .as_f64()
        .filter(|z| z.is_finite() && *z >= 0.0)? as u64;
    let g = x.get("g")?.as_str().filter(|g| g.len() <= 32)?;
    let w = x.get("w").cloned().unwrap_or(Value::Null);
    let art = s.split(':').next().unwrap_or("");
    let gueltig = w.is_null()
        || (art == "kontakt" && kontakt_wert_lesen(&w).is_some())
        || (art == "gruppe" && gruppen_wert_lesen(&w).is_some())
        || (s == "einstellungen" && einstellungen_lesen(&w).is_some())
        || (art == "geraet" && geraetename_lesen(&w).is_some())
        || (art == crate::stumm::ART && crate::stumm::wert_gueltig(&w))
        || (art == crate::quittungen::ART && crate::quittungen::wert_gueltig(&w))
        || (art == "geoeffnet" && w.get("zeit").and_then(Value::as_f64).is_some());
    gueltig.then(|| Eintrag {
        s: s.to_owned(),
        z,
        g: g.to_owned(),
        w,
    })
}

/// Synced part of a contact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KontaktWert {
    pub name: String,
    pub identitaet: String,
    /// Never `schluessel_geaendert`.
    pub zustand: Kontaktzustand,
    pub weg: Weg,
    pub angelegt: u64,
    /// Mailbox id of the contact group.
    pub postfach: String,
    /// Own request still unanswered (AE-28). Written only while true, so an answered one looks
    /// like the item of a version without the field.
    pub angefragt: bool,
}

impl KontaktWert {
    pub fn json(&self) -> Value {
        let mut w = json!({
            "name": self.name,
            "identitaet": self.identitaet,
            "zustand": self.zustand,
            "weg": self.weg,
            "angelegt": self.angelegt,
            "postfach": self.postfach,
        });
        if self.angefragt {
            w["angefragt"] = json!(true);
        }
        w
    }
}

pub fn kontakt_wert_lesen(w: &Value) -> Option<KontaktWert> {
    let name = w.get("name")?.as_str().filter(|n| n.len() <= 64)?;
    let identitaet = w.get("identitaet")?.as_str().filter(|n| n.len() <= 4096)?;
    let zustand = match w.get("zustand")?.as_str()? {
        "verifiziert" => Kontaktzustand::Verifiziert,
        "unverifiziert" => Kontaktzustand::Unverifiziert,
        _ => return None,
    };
    let weg = match w.get("weg")?.as_str()? {
        "qr" => Weg::Qr,
        "code" => Weg::Code,
        "name" => Weg::Name,
        _ => return None,
    };
    let angelegt = w.get("angelegt")?.as_f64()? as u64;
    let postfach = w.get("postfach")?.as_str().filter(|p| p.len() == 43)?;
    Some(KontaktWert {
        name: name.to_owned(),
        identitaet: identitaet.to_owned(),
        zustand,
        weg,
        angelegt,
        postfach: postfach.to_owned(),
        angefragt: w.get("angefragt").and_then(Value::as_bool) == Some(true),
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GruppenWert {
    pub postfach: String,
    pub angelegt: u64,
}

pub fn gruppen_wert_lesen(w: &Value) -> Option<GruppenWert> {
    Some(GruppenWert {
        postfach: w
            .get("postfach")?
            .as_str()
            .filter(|p| p.len() == 43)?
            .to_owned(),
        angelegt: w.get("angelegt")?.as_f64()? as u64,
    })
}

pub fn einstellungen_lesen(w: &Value) -> Option<Regel> {
    regel_lesen(w.get("selbstloeschen")?)
}

pub fn geraetename_lesen(w: &Value) -> Option<String> {
    let t = w.get("name")?.as_str()?.trim();
    (!t.is_empty() && t.chars().count() <= MAX_GERAETENAME).then(|| t.to_owned())
}

/// Synced part of a contact (a local key change keeps the verification state from before).
pub fn kontakt_wert(k: &Kontakt) -> KontaktWert {
    KontaktWert {
        name: k.name.clone(),
        identitaet: k.identitaet.clone(),
        zustand: if k.zustand == Kontaktzustand::SchluesselGeaendert {
            k.vorher.unwrap_or(Kontaktzustand::Unverifiziert)
        } else {
            k.zustand
        },
        weg: k.weg,
        angelegt: k.angelegt,
        postfach: k.postfach.id.clone(),
        angefragt: k.angefragt,
    }
}

/// Applies the synced verification state, way and creation time to the local contact. Only for
/// the same account identity: a verification of other keys never carries over (PC-12).
pub fn zustand_uebernehmen(k: &Kontakt, w: &KontaktWert) -> Option<Kontakt> {
    if w.identitaet != k.identitaet {
        return None;
    }
    let mut neu = k.clone();
    if k.zustand == Kontaktzustand::SchluesselGeaendert {
        neu.vorher = Some(w.zustand);
    } else {
        neu.zustand = w.zustand;
    }
    neu.weg = w.weg;
    neu.angelegt = w.angelegt;
    // An answer seen by one device counts for all; a late item never makes it open again.
    neu.angefragt = k.angefragt && w.angefragt;
    (kontakt_wert(&neu).zustand != kontakt_wert(k).zustand
        || neu.angefragt != k.angefragt
        || neu.weg != k.weg
        || neu.angelegt != k.angelegt)
        .then_some(neu)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letzter_schreiber_gewinnt() {
        let mut s = Stand::default();
        let e = setzen(&mut s, "geraet:a", json!({"name": "Handy"}), "A", 10).unwrap();
        assert_eq!(e.z, 10);
        assert!(setzen(&mut s, "geraet:a", json!({"name": "Handy"}), "A", 11).is_none());
        // A lagging clock still moves forward.
        assert_eq!(
            setzen(&mut s, "geraet:a", json!({"name": "Neu"}), "A", 5)
                .unwrap()
                .z,
            11
        );
        let alt = json!({"s": "geraet:a", "z": 11, "g": "0", "w": {"name": "Alt"}});
        let gleich_groesser = json!({"s": "geraet:a", "z": 11, "g": "B", "w": {"name": "B"}});
        assert!(zusammenfuehren(&mut s, &[alt]).is_empty());
        assert_eq!(zusammenfuehren(&mut s, &[gleich_groesser]).len(), 1);
        assert_eq!(s.eintraege["geraet:a"].w["name"], "B");
        // Invalid values are ignored.
        let falsch = [
            json!({"s": "kontakt:x", "z": 99, "g": "Z", "w": {"name": "x"}}),
            json!({"s": "einstellungen", "z": 99, "g": "Z", "w": {"selbstloeschen": {"nachAnsehen": 1, "ungesehen": 1}}}),
            json!({"s": "geraet:a", "z": 99, "g": "Z", "w": {"name": "x".repeat(41)}}),
        ];
        assert!(zusammenfuehren(&mut s, &falsch).is_empty());
        let loeschen = json!({"s": "geraet:a", "z": 99, "g": "Z", "w": null});
        assert_eq!(zusammenfuehren(&mut s, &[loeschen]).len(), 1);
    }

    #[test]
    fn kontaktwert() {
        let w = json!({"name": "bob", "identitaet": "x", "zustand": "verifiziert", "weg": "qr", "angelegt": 3, "postfach": "a".repeat(43)});
        let k = kontakt_wert_lesen(&w).unwrap();
        assert_eq!(k.json(), w);
        assert!(!k.angefragt);
        let mut offen = w.clone();
        offen["angefragt"] = json!(true);
        let k = kontakt_wert_lesen(&offen).unwrap();
        assert!(k.angefragt);
        assert_eq!(k.json(), offen);
        let mut ungueltig = w;
        ungueltig["zustand"] = json!("schluessel_geaendert");
        assert!(kontakt_wert_lesen(&ungueltig).is_none());
    }
}
