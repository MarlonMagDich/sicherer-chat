//! Operator commands (work directly on the database in `CHAT_DATEN`, also while the server runs):
//!
//! - `server einladung` prints a new one-time registration invite (valid 7 days).
//! - `server einladung pruefer` prints a reusable store-review invite (180 days, 25 uses).
//! - `server einladung tester` prints a single-use invite for the closed Play test (60 days).
//! - `server einladung zurueckziehen <code|id>` revokes an unused invite of any creator (BA-17).
//! - `server registrierung` prints the current registration mode.
//! - `server registrierung offen|einladung` switches it (overrides `CHAT_REGISTRIERUNG`).
//! - `server meldungen` lists sealed reports; `server meldungen loeschen <id>` deletes one.
//! - `server geraeteschluessel` prints the public device-confirmation key (base64, BA-21) of
//!   `CHAT_GERAETE_SCHLUESSEL`, the value the apps pin.

use crate::{Konfig, Registrierung, Zustand, ablauf::SystemUhr, db, einladungen, konto, meldungen};

pub const HILFE: &str = "usage: server                                 run the server
       server einladung                       new registration invite (7 days)
       server einladung pruefkontakt          invite for the App Review test contact (no attestation, D-30)
       server einladung pruefer               reusable store-review invite (180 days, 25 uses)
       server einladung tester                single-use invite for a closed-test tester (60 days)
       server einladung zurueckziehen <code>  revoke an unused invite (code or id)
       server registrierung [offen|einladung] show or set the registration mode
       server meldungen [loeschen <id>]       list sealed reports or delete one
       server konto entfernen <benutzername>  remove an account after a report (terms of use)
       server geraeteschluessel               public device-confirmation key (base64)";

/// Runs a subcommand; `None` if `argumente` names none (then the server starts).
pub fn ausfuehren(argumente: &[String], konfig: &Konfig) -> Option<Result<String, String>> {
    let erstes = argumente.first()?;
    let z = match Zustand::oeffnen(konfig.clone(), std::sync::Arc::new(SystemUhr)) {
        Ok(z) => z,
        Err(e) => return Some(Err(e)),
    };
    Some(befehl(&z, erstes, &argumente[1..]))
}

fn befehl(z: &Zustand, befehl: &str, rest: &[String]) -> Result<String, String> {
    match (befehl, rest) {
        ("einladung", []) => {
            einladungen::einladung_anlegen(&z.db(), None, z.jetzt()).map_err(|e| format!("{e:?}"))
        }
        ("einladung", [p]) if p == "pruefkontakt" => {
            einladungen::pruefkontakt_einladung_anlegen(&z.db(), z.jetzt())
                .map_err(|e| format!("{e:?}"))
        }
        ("einladung", [p]) if p == "pruefer" => {
            einladungen::pruefer_einladung_anlegen(&z.db(), z.jetzt()).map_err(|e| format!("{e:?}"))
        }
        ("einladung", [p]) if p == "tester" => {
            einladungen::tester_einladung_anlegen(&z.db(), z.jetzt()).map_err(|e| format!("{e:?}"))
        }
        ("einladung", [z2, code]) if z2 == "zurueckziehen" => {
            match einladungen::einladung_loeschen(&z.db(), code, z.jetzt())
                .map_err(|e| format!("{e:?}"))?
            {
                true => Ok("einladung zurueckgezogen".into()),
                false => Err("einladung nicht gefunden".into()),
            }
        }
        ("konto", [e, name]) if e == "entfernen" => {
            match konto::entfernen_nach_name(&mut z.db(), name).map_err(|e| format!("{e:?}"))? {
                true => Ok("konto entfernt".into()),
                false => Err("konto nicht gefunden".into()),
            }
        }
        ("registrierung", []) => konto::registrierung(z)
            .map(|r| r.als_text().to_string())
            .map_err(|e| format!("{e:?}")),
        ("registrierung", [modus]) => {
            let r = Registrierung::lesen(modus).ok_or_else(|| HILFE.to_string())?;
            db::einstellung_setzen(&z.db(), "registrierung", r.als_text())
                .map_err(|e| e.to_string())?;
            Ok(format!("registrierung: {}", r.als_text()))
        }
        ("meldungen", []) => meldungen::liste(z).map_err(|e| format!("{e:?}")),
        ("meldungen", [l, id]) if l == "loeschen" => {
            let id: i64 = id.parse().map_err(|_| HILFE.to_string())?;
            match meldungen::loeschen(z, id).map_err(|e| format!("{e:?}"))? {
                true => Ok(format!("meldung {id} geloescht")),
                false => Err(format!("meldung {id} nicht gefunden")),
            }
        }
        ("geraeteschluessel", []) => {
            use base64::Engine;
            let s = z
                .konfig
                .geraeteschluessel
                .as_ref()
                .ok_or("CHAT_GERAETE_SCHLUESSEL not set")?;
            Ok(base64::engine::general_purpose::STANDARD.encode(s.oeffentlich()))
        }
        _ => Err(HILFE.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn befehle() {
        let d = tempfile::tempdir().unwrap();
        let k = Konfig {
            daten: d.path().to_path_buf(),
            ..Konfig::default()
        };
        assert!(ausfuehren(&[], &k).is_none());
        let code = ausfuehren(&args(&["einladung"]), &k).unwrap().unwrap();
        assert_eq!(code.len(), 39);
        let zurueck = |c: &str| ausfuehren(&args(&["einladung", "zurueckziehen", c]), &k).unwrap();
        assert_eq!(zurueck(&code).unwrap(), "einladung zurueckgezogen");
        assert!(zurueck(&code).is_err());
        assert!(zurueck("kein-code").is_err());
        assert_eq!(
            ausfuehren(&args(&["registrierung"]), &k).unwrap().unwrap(),
            "einladung"
        );
        ausfuehren(&args(&["registrierung", "offen"]), &k)
            .unwrap()
            .unwrap();
        assert_eq!(
            ausfuehren(&args(&["registrierung"]), &k).unwrap().unwrap(),
            "offen"
        );
        assert!(
            ausfuehren(&args(&["registrierung", "alle"]), &k)
                .unwrap()
                .is_err()
        );
        assert!(ausfuehren(&args(&["unbekannt"]), &k).unwrap().is_err());
        assert_eq!(
            ausfuehren(&args(&["konto", "entfernen", "niemand"]), &k).unwrap(),
            Err("konto nicht gefunden".into())
        );
        let z = Zustand::oeffnen(k.clone(), std::sync::Arc::new(SystemUhr)).unwrap();
        z.db()
            .execute("INSERT INTO konten (name, tag) VALUES ('boese', 0)", [])
            .unwrap();
        assert_eq!(
            ausfuehren(&args(&["konto", "entfernen", "boese"]), &k).unwrap(),
            Ok("konto entfernt".into())
        );
        let rest: i64 = z
            .db()
            .query_row(
                "SELECT count(*) FROM konten WHERE name = 'boese'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(rest, 0);
    }
}
