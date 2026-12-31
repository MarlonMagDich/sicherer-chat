//! Local store of real groups (port of `web/src/lib/gruppenliste.ts`; R-06): one encrypted store
//! record `gruppen`. Name, admins and members mirror the MLS group (refreshed after every
//! commit); the kern state is the truth.

use serde::{Deserialize, Serialize};

use crate::api::b64;
use crate::dateien::ist_format;
use crate::fehler::Ergebnis;
use crate::kontakte::{self, Gruppenpostfach, KontaktGeraet};
use crate::konto;
use crate::sperre::Entsperrt;
use crate::tresor::Tresor;

/// Maximum accounts per group (R-06, enforced in the kern too).
pub const MAX_MITGLIEDER: usize = 50;
/// Maximum group name length (characters; the kern allows 256 bytes).
pub const MAX_GRUPPENNAME: usize = 60;
const DATENSATZ: &str = "gruppen";

/// Received group name for display (PC2-03): no control or invisible format characters (the
/// zero-width joiner of emoji sequences stays), whitespace collapsed, at most 60 characters.
pub fn gruppenname_sauber(name: Option<&str>) -> Option<String> {
    let n: String = name
        .unwrap_or("")
        .chars()
        .filter_map(|z| match z {
            '\u{200D}' => Some(z),
            '\t' | '\n' => Some(' '),
            z if z.is_control() || ist_format(z) => None,
            z => Some(z),
        })
        .collect();
    let n = n.split_whitespace().collect::<Vec<_>>().join(" ");
    let n: String = n.chars().take(MAX_GRUPPENNAME).collect();
    (!n.is_empty()).then_some(n)
}

/// One account in a group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gruppenmitglied {
    pub name: String,
    /// Account identity (base64url).
    pub identitaet: String,
    pub admin: bool,
    /// This account.
    pub eigen: bool,
    /// Leaf indices of its devices (current epoch).
    pub leaves: Vec<u32>,
    pub geraete: Vec<KontaktGeraet>,
}

/// Own leave requested: time and the epoch of the proposals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verlassen {
    pub zeit: u64,
    pub epoche: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gruppeneintrag {
    /// MLS group id, base64url.
    pub gruppe: String,
    pub name: String,
    pub postfach: Gruppenpostfach,
    pub mitglieder: Vec<Gruppenmitglied>,
    /// This account is admin.
    pub admin: bool,
    pub angelegt: u64,
    #[serde(default)]
    pub verlassen: Option<Verlassen>,
}

/// Groups kern members by account (own account first, then by name).
pub fn mitglieder_gruppieren(m: &[kern::sitzung::Mitglied], selbst: &[u8]) -> Vec<Gruppenmitglied> {
    let s = b64(selbst);
    let mut aus: Vec<Gruppenmitglied> = Vec::new();
    for x in m {
        let id = b64(&x.identitaet);
        let i = match aus.iter().position(|g| g.identitaet == id) {
            Some(i) => i,
            None => {
                aus.push(Gruppenmitglied {
                    name: x.benutzername.clone(),
                    eigen: id == s,
                    identitaet: id,
                    admin: x.admin,
                    leaves: Vec::new(),
                    geraete: Vec::new(),
                });
                aus.len() - 1
            }
        };
        aus[i].leaves.push(x.index);
        aus[i].geraete.push(KontaktGeraet::von(x));
    }
    aus.sort_by(|a, b| b.eigen.cmp(&a.eigen).then_with(|| a.name.cmp(&b.name)));
    aus
}

#[derive(Serialize, Deserialize)]
struct Datensatz {
    v: u8,
    gruppen: Vec<Gruppeneintrag>,
}

/// All groups, sorted by name.
pub fn alle(t: &Tresor) -> Ergebnis<Vec<Gruppeneintrag>> {
    let mut l = t
        .lesen_json::<Datensatz>(DATENSATZ)?
        .map(|d| d.gruppen)
        .unwrap_or_default();
    l.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(l)
}

pub fn zu_gruppe(t: &Tresor, gruppe: &str) -> Ergebnis<Option<Gruppeneintrag>> {
    Ok(alle(t)?.into_iter().find(|g| g.gruppe == gruppe))
}

pub fn speichern(t: &Tresor, g: Gruppeneintrag) -> Ergebnis<Gruppeneintrag> {
    let mut l = alle(t)?;
    match l.iter_mut().find(|x| x.gruppe == g.gruppe) {
        Some(x) => *x = g.clone(),
        None => l.push(g.clone()),
    }
    t.schreiben_json(DATENSATZ, &Datensatz { v: 1, gruppen: l })?;
    Ok(g)
}

pub fn entfernen(t: &Tresor, gruppe: &str) -> Ergebnis<()> {
    let mut l = alle(t)?;
    l.retain(|g| g.gruppe != gruppe);
    t.schreiben_json(DATENSATZ, &Datensatz { v: 1, gruppen: l })
}

/// Joins a group from a Welcome (envelope frame `gruppe`, secret = mailbox id). Accepted only
/// for a real group of ≤ 50 accounts whose Welcome was created by an admin who is a known
/// contact – by account identity – or this account; anything else is dropped (PA-04). Returns the
/// group and the username of the inviting account (`None`: an own device).
pub fn welcome_annehmen(
    e: &mut Entsperrt,
    welcome: &[u8],
    postfach_id: &[u8],
    jetzt: u64,
) -> Ergebnis<Option<(Gruppeneintrag, Option<String>)>> {
    if postfach_id.len() != 32 {
        return Ok(None);
    }
    let (g, absender) = e.kern.beitreten_mit_absender(welcome)?;
    let id = b64(&g);
    if zu_gruppe(&e.tresor, &id)?.is_some() {
        return Ok(None);
    }
    let r = (|| -> Ergebnis<Option<(Gruppeneintrag, Option<String>)>> {
        if kontakte::zu_gruppe(&e.tresor, &id)?.is_some() {
            return Ok(None);
        }
        let Some(name) = gruppenname_sauber(e.kern.gruppenname(&g)?.as_deref()) else {
            return Ok(None);
        };
        let selbst = e.kern.identitaet()?;
        let mitglieder = mitglieder_gruppieren(&e.kern.mitglieder(&g)?, &selbst);
        if mitglieder.len() > MAX_MITGLIEDER {
            return Ok(None);
        }
        let kontakte = kontakte::alle(&e.tresor)?;
        let Some(von) = mitglieder
            .iter()
            .find(|m| m.leaves.contains(&absender))
            .filter(|m| {
                m.admin && (m.eigen || kontakte.iter().any(|k| k.identitaet == m.identitaet))
            })
        else {
            return Ok(None);
        };
        let einladend = (!von.eigen).then(|| von.name.clone());
        let p = e.kern.postfach(&g)?;
        let eintrag = speichern(
            &e.tresor,
            Gruppeneintrag {
                gruppe: id.clone(),
                name,
                postfach: Gruppenpostfach {
                    id: b64(postfach_id),
                    token: b64(p.token.as_ref()),
                    epoche: p.epoche,
                },
                admin: mitglieder.iter().any(|m| m.eigen && m.admin),
                mitglieder,
                angelegt: jetzt,
                verlassen: None,
            },
        )?;
        Ok(Some((eintrag, einladend)))
    })();
    if !matches!(r, Ok(Some(_))) {
        let _ = e.kern.gruppe_loeschen(&g);
    }
    konto::speichern(e)?;
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namen_saeubern() {
        assert_eq!(
            gruppenname_sauber(Some("  Fa\u{202E}mi\tlie\u{0007} ")).as_deref(),
            Some("Fami lie")
        );
        assert_eq!(
            gruppenname_sauber(Some("👨\u{200D}👩")).as_deref(),
            Some("👨\u{200D}👩")
        );
        assert_eq!(gruppenname_sauber(Some("\u{200B}")), None);
        assert_eq!(
            gruppenname_sauber(Some(&"x".repeat(70))).map(|n| n.len()),
            Some(60)
        );
    }
}
