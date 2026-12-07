//! Operator commands (work directly on the database in `CHAT_DATEN`, also while the server runs):
//!
//! - `server einladung` prints a new one-time registration invite (valid 7 days).
//! - `server registrierung` prints the current registration mode.
//! - `server registrierung offen|einladung` switches it (overrides `CHAT_REGISTRIERUNG`).
//! - `server meldungen` lists sealed reports; `server meldungen loeschen <id>` deletes one.

use crate::{Konfig, Registrierung, Zustand, ablauf::SystemUhr, db, einladungen, konto, meldungen};

pub const HILFE: &str = "usage: server                                 run the server
       server einladung                       new registration invite (7 days)
       server registrierung [offen|einladung] show or set the registration mode
       server meldungen [loeschen <id>]       list sealed reports or delete one";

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
    }
}
