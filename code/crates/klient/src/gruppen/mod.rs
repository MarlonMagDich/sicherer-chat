//! Real groups (port of `web/src/lib/gruppen.ts`; R-06, D-15): native MLS groups of up to 50
//! accounts with one group mailbox.
//! - Create: kern group with name + this account as admin in a group-context extension, Add of
//!   every device of the chosen contacts (and own other devices), merged at once (no mailbox
//!   yet), `gruppe_anlegen`, Welcome in an envelope (frame `gruppe`, secret = mailbox id) per
//!   device inbox.
//! - Add / remove / rename / admins: one commit each, deposited like an Update (server orders;
//!   `epoche_veraltet` → process the winner, retry); Welcomes leave only after the ack.
//! - Leave: Remove proposals for all own leaves; any other member commits them after the fetch.
//!
//! The kern enforces the admin policy on every commit (`gruppeninfo.rs`), this only mirrors it.

pub mod liste;

use serde_json::json;

use crate::Klient;
use crate::api::{aus_b64, b64};
use crate::beziehung::{Rahmen, Rahmenweg, geraete_abrufen, rahmen_kodieren};
use crate::fehler::{Ergebnis, KlientFehler};
use crate::kontakte::{self, Gruppenpostfach, Kontakt, Kontaktzustand};
use crate::konto;
use crate::mitgliedsstand::{Lage, Mitgliedsstand};
use crate::nachrichten::empfangen::{abholen_jetzt, welcomes_senden};
use crate::nachrichten::epochen::Commitausgang;
use crate::nachrichten::gruppenzeilen;
use crate::nachrichten::inhalt::{Chat, MAX_EIGENE_SEQS, Umschlagziel};
use crate::nachrichten::senden::{Erzeugt, commit_jetzt};
use crate::nachrichten::teilnahme::{self, Teilnahme};
use crate::nachrichten::{Lauf, chat_entfernen, chat_laden, chat_sichern, mit_lauf};
use crate::sperre::Entsperrt;
use liste::{
    Gruppeneintrag, Gruppenmitglied, MAX_GRUPPENNAME, MAX_MITGLIEDER, Verlassen,
    mitglieder_gruppieren,
};

const WIEDERHOLUNGEN: usize = 4;

type Erzeuger = Box<dyn FnOnce(&mut Entsperrt) -> Ergebnis<Option<Erzeugt>> + Send>;

fn fehler(text: &str) -> KlientFehler {
    KlientFehler::eingabe(text)
}

/// Trimmed group name, or a German error.
pub fn gruppenname_pruefen(name: &str) -> Ergebnis<String> {
    let n = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if n.is_empty() {
        return Err(fehler("Bitte gib einen Gruppennamen ein."));
    }
    if n.chars().count() > MAX_GRUPPENNAME {
        return Err(fehler(&format!("Höchstens {MAX_GRUPPENNAME} Zeichen.")));
    }
    Ok(n)
}

/// A device to invite: inbox address, inbox-key certificate and the account identity.
struct Empfaenger {
    ausweis: Vec<u8>,
    postfach: Vec<u8>,
    identitaet: Vec<u8>,
}

#[derive(Default)]
struct Geraete {
    pakete: Vec<Vec<u8>>,
    empfaenger: Vec<Empfaenger>,
}

/// Key packages of every device of `name`, checked against the expected account identity.
async fn geraete_holen(
    l: &mut Lauf<'_>,
    name: &str,
    identitaet: Option<&str>,
) -> Ergebnis<Geraete> {
    let liste = match geraete_abrufen(l.api, l.e, name).await {
        Err(f) if f.code() == Some("nicht_gefunden") => return Ok(Geraete::default()),
        r => r?,
    };
    let mut aus = Geraete::default();
    let mut identitaet = identitaet.map(str::to_owned);
    for g in liste {
        let info = l.e.kern.paket_info(&g.paket)?;
        // The server must not swap keys: every package belongs to the known account.
        if info.benutzername != name
            || identitaet
                .as_ref()
                .is_some_and(|i| *i != b64(&info.identitaet))
        {
            return Err(fehler(&format!(
                "Die Schlüssel von {name} passen nicht zum Kontakt."
            )));
        }
        identitaet.get_or_insert_with(|| b64(&info.identitaet));
        aus.pakete.push(g.paket);
        aus.empfaenger.push(Empfaenger {
            ausweis: g.ausweis,
            postfach: g.postfach,
            identitaet: info.identitaet,
        });
    }
    Ok(aus)
}

/// Devices of the given contacts plus (optionally) this account's other devices.
async fn geraete_sammeln(
    l: &mut Lauf<'_>,
    kontakte: &[Kontakt],
    eigene: bool,
) -> Ergebnis<Geraete> {
    let mut aus = Geraete::default();
    for k in kontakte {
        let g = geraete_holen(l, &k.name, Some(&k.identitaet)).await?;
        if g.pakete.is_empty() {
            return Err(fehler(&format!(
                "{} hat gerade kein erreichbares Gerät.",
                k.name
            )));
        }
        aus.pakete.extend(g.pakete);
        aus.empfaenger.extend(g.empfaenger);
    }
    if eigene {
        let name = l.e.daten.name.clone();
        let selbst = b64(&l.e.kern.identitaet()?);
        let g = geraete_holen(l, &name, Some(&selbst)).await?;
        aus.pakete.extend(g.pakete);
        aus.empfaenger.extend(g.empfaenger);
    }
    Ok(aus)
}

/// Welcome envelopes (frame `gruppe`, secret = mailbox id), one per device inbox.
fn einladungen(
    e: &Entsperrt,
    empfaenger: &[Empfaenger],
    welcome: Option<Vec<u8>>,
    postfach_id: &[u8],
) -> Ergebnis<Vec<Umschlagziel>> {
    let welcome = welcome.ok_or_else(|| KlientFehler::intern("kein welcome"))?;
    let rahmen = rahmen_kodieren(&Rahmen {
        weg: Rahmenweg::Gruppe,
        geheimnis: postfach_id.to_vec(),
        welcome,
    })?;
    empfaenger
        .iter()
        .map(|x| {
            Ok(Umschlagziel {
                postfach: b64(&x.postfach),
                daten: b64(&e.kern.verschliessen(
                    &x.ausweis,
                    &x.identitaet,
                    kern::umschlag::Art::Welcome,
                    &rahmen,
                )?),
            })
        })
        .collect()
}

fn kontakte_gueltig(kontakte: &[Kontakt]) -> Ergebnis<()> {
    match kontakte.iter().find(|k| kontakte::pausiert(k)) {
        Some(p) => Err(fehler(&format!(
            "Bestätige zuerst die neuen Schlüssel von {}.",
            p.name
        ))),
        None => Ok(()),
    }
}

/// Creates a group with the chosen contacts; this account is its admin.
pub async fn anlegen(
    l: &mut Lauf<'_>,
    name: &str,
    kontakte: &[Kontakt],
) -> Ergebnis<Gruppeneintrag> {
    let n = gruppenname_pruefen(name)?;
    if kontakte.is_empty() {
        return Err(fehler("Wähle mindestens einen Kontakt aus."));
    }
    if kontakte.len() + 1 > MAX_MITGLIEDER {
        return Err(fehler(&format!(
            "Eine Gruppe hat höchstens {MAX_MITGLIEDER} Mitglieder."
        )));
    }
    kontakte_gueltig(kontakte)?;
    let geraete = geraete_sammeln(l, kontakte, true).await?;
    let g = l.e.kern.gruppe_erstellen_mit_name(&n)?;
    let r = anlegen_in(l, &g, &n, geraete).await;
    if r.is_err() {
        let _ = l.e.kern.gruppe_loeschen(&g);
        let _ = konto::speichern(l.e);
    }
    r
}

async fn anlegen_in(
    l: &mut Lauf<'_>,
    g: &[u8],
    n: &str,
    geraete: Geraete,
) -> Ergebnis<Gruppeneintrag> {
    let pakete: Vec<&[u8]> = geraete.pakete.iter().map(Vec::as_slice).collect();
    let a = l.e.kern.hinzufuegen(g, &pakete)?;
    // No mailbox exists yet, so nobody can race this commit: merge it right away.
    let wechsel = l.e.kern.bestaetigt(g)?;
    let p = l.e.kern.postfach(g)?;
    konto::speichern(l.e)?;
    l.relais
        .anfrage(
            l.api,
            l.e,
            "gruppe_anlegen",
            json!({ "postfach": b64(&p.id), "token": b64(p.token.as_ref()), "epoche": p.epoche }),
        )
        .await?;
    let umschlaege = einladungen(l.e, &geraete.empfaenger, a.welcome, &p.id)?;
    let selbst = l.e.kern.identitaet()?;
    let mitglieder = mitglieder_gruppieren(&l.e.kern.mitglieder(g)?, &selbst);
    let jetzt = l.jetzt();
    let e = liste::speichern(
        &l.e.tresor,
        Gruppeneintrag {
            gruppe: b64(g),
            name: n.to_owned(),
            postfach: Gruppenpostfach {
                id: b64(&p.id),
                token: b64(p.token.as_ref()),
                epoche: p.epoche,
            },
            mitglieder,
            admin: true,
            angelegt: jetzt,
            verlassen: None,
        },
    )?;
    let mut c = chat_laden(l, &e.gruppe)?;
    c.welcome_ausgang = umschlaege;
    c.aktivitaet = jetzt;
    gruppenzeilen::commit_anwenden(l, &mut c, &wechsel)?;
    konto::speichern(l.e)?;
    chat_sichern(l, &c)?;
    let _ = welcomes_senden(l, &mut c).await;
    chat_sichern(l, &c)?;
    l.kontakte_geaendert = true;
    Ok(e)
}

fn eintrag(l: &Lauf<'_>, gruppe: &str) -> Ergebnis<Gruppeneintrag> {
    liste::zu_gruppe(&l.e.tresor, gruppe)?.ok_or_else(|| fehler("Gruppe nicht gefunden."))
}

fn admin_pruefen(e: &Gruppeneintrag) -> Ergebnis<()> {
    if e.admin {
        Ok(())
    } else {
        Err(fehler("Nur Admins können das ändern."))
    }
}

fn mitglied<'x>(e: &'x Gruppeneintrag, identitaet: &str) -> Ergebnis<&'x Gruppenmitglied> {
    e.mitglieder
        .iter()
        .find(|m| m.identitaet == identitaet)
        .ok_or_else(|| fehler("Dieses Mitglied ist nicht in der Gruppe."))
}

/// A membership change (admins only).
pub enum Aenderung {
    Hinzufuegen(Vec<Kontakt>),
    Entfernen(String),
    Umbenennen(String),
    Admin(String, bool),
}

/// One membership commit: catch up, settle a pending commit, create ours, deposit; on a lost
/// race the winner is processed and the change is built again (the admin check runs anew).
pub async fn verwalten(l: &mut Lauf<'_>, gruppe: &str, a: Aenderung) -> Ergebnis<()> {
    if let Aenderung::Hinzufuegen(k) = &a {
        if k.is_empty() {
            return Ok(());
        }
        kontakte_gueltig(k)?;
    }
    let mut c = chat_laden(l, gruppe)?;
    let r = verwalten_in(l, &mut c, &a).await;
    chat_sichern(l, &c)?;
    r
}

async fn verwalten_in(l: &mut Lauf<'_>, c: &mut Chat, a: &Aenderung) -> Ergebnis<()> {
    let g = aus_b64(&c.gruppe)?;
    for _ in 0..WIEDERHOLUNGEN {
        abholen_jetzt(l, c).await?;
        if c.beendet {
            return Err(fehler("Du bist nicht mehr Mitglied dieser Gruppe."));
        }
        if c.gestoert {
            return Err(fehler(
                "Diese Gruppe ist gestört. Lege eine neue Gruppe an.",
            ));
        }
        if c.offener_commit.is_some() {
            if commit_jetzt::<fn(&mut Entsperrt) -> _>(l, c, None).await? == Commitausgang::Offen {
                return Err(KlientFehler::netzwerk());
            }
            continue;
        }
        let e = eintrag(l, &c.gruppe)?;
        if e.verlassen.is_some() {
            return Err(fehler("Du verlässt diese Gruppe gerade."));
        }
        admin_pruefen(&e)?;
        let erzeugt: Erzeuger = match a {
            Aenderung::Hinzufuegen(kontakte) => {
                let neu: Vec<Kontakt> = kontakte
                    .iter()
                    .filter(|k| !e.mitglieder.iter().any(|m| m.identitaet == k.identitaet))
                    .cloned()
                    .collect();
                if neu.is_empty() {
                    return Err(fehler("Diese Kontakte sind schon in der Gruppe."));
                }
                if e.mitglieder.len() + neu.len() > MAX_MITGLIEDER {
                    return Err(fehler(&format!(
                        "Eine Gruppe hat höchstens {MAX_MITGLIEDER} Mitglieder."
                    )));
                }
                let geraete = geraete_sammeln(l, &neu, false).await?;
                let (g, postfach) = (g.clone(), aus_b64(&e.postfach.id)?);
                Box::new(move |x: &mut Entsperrt| {
                    let pakete: Vec<&[u8]> = geraete.pakete.iter().map(Vec::as_slice).collect();
                    let ausgang = x.kern.hinzufuegen(&g, &pakete)?;
                    let u =
                        einladungen(x, &geraete.empfaenger, ausgang.welcome.clone(), &postfach)?;
                    Ok(Some((ausgang, u)))
                })
            }
            Aenderung::Entfernen(identitaet) => {
                let m = mitglied(&e, identitaet)?;
                if m.eigen {
                    return Err(fehler("Zum Austreten „Gruppe verlassen“ verwenden."));
                }
                let (g, leaves) = (g.clone(), m.leaves.clone());
                Box::new(move |x: &mut Entsperrt| {
                    Ok(Some((x.kern.entfernen(&g, &leaves)?, Vec::new())))
                })
            }
            Aenderung::Umbenennen(name) => {
                let admins = admin_leaves(e.mitglieder.iter().filter(|m| m.admin));
                let (g, name) = (g.clone(), name.clone());
                Box::new(move |x: &mut Entsperrt| {
                    Ok(Some((x.kern.info_setzen(&g, &name, &admins)?, Vec::new())))
                })
            }
            Aenderung::Admin(identitaet, admin) => {
                mitglied(&e, identitaet)?;
                let admins: Vec<&Gruppenmitglied> = e
                    .mitglieder
                    .iter()
                    .filter(|m| {
                        if &m.identitaet == identitaet {
                            *admin
                        } else {
                            m.admin
                        }
                    })
                    .collect();
                if admins.is_empty() {
                    return Err(fehler("Eine Gruppe braucht mindestens einen Admin."));
                }
                let leaves = admin_leaves(admins.into_iter());
                let (g, name) = (g.clone(), e.name.clone());
                Box::new(move |x: &mut Entsperrt| {
                    Ok(Some((x.kern.info_setzen(&g, &name, &leaves)?, Vec::new())))
                })
            }
        };
        match commit_jetzt(l, c, Some(erzeugt)).await? {
            Commitausgang::Bestaetigt | Commitausgang::NichtFaellig => {
                l.kontakte_geaendert = true;
                return Ok(());
            }
            Commitausgang::Offen => return Err(KlientFehler::netzwerk()),
            Commitausgang::Verloren => {}
        }
    }
    Err(fehler(
        "Die Gruppe wurde gerade gleichzeitig geändert. Bitte versuche es noch einmal.",
    ))
}

fn admin_leaves<'x>(m: impl Iterator<Item = &'x Gruppenmitglied>) -> Vec<u32> {
    m.flat_map(|m| m.leaves.iter().copied()).collect()
}

/// Leaves the group: Remove proposals for all own devices; another member commits them. The
/// last admin has to appoint another admin first. Alone in the group: the mailbox is deleted.
pub async fn verlassen(l: &mut Lauf<'_>, gruppe: &str) -> Ergebnis<()> {
    let mut c = chat_laden(l, gruppe)?;
    let r = verlassen_in(l, &mut c).await;
    chat_sichern(l, &c)?;
    r
}

async fn verlassen_in(l: &mut Lauf<'_>, c: &mut Chat) -> Ergebnis<()> {
    let _ = abholen_jetzt(l, c).await;
    if c.beendet {
        return Ok(());
    }
    let e = eintrag(l, &c.gruppe)?;
    let andere: Vec<_> = e.mitglieder.iter().filter(|m| !m.eigen).collect();
    if andere.is_empty() {
        let t = teilnahme::teilnahme(l.e, &c.gruppe)?;
        match l
            .relais
            .anfrage(l.api, l.e, "gruppe_loeschen", t.ziel())
            .await
        {
            Err(f) if f.code() != Some("nicht_gefunden") => return Err(f),
            _ => {}
        }
        c.beendet = true;
        return Ok(());
    }
    if e.admin && !andere.iter().any(|m| m.admin) {
        return Err(fehler("Ernenne zuerst ein anderes Mitglied zum Admin."));
    }
    austritt_vorschlagen(l, c).await
}

/// Deposits the leave proposals of the current epoch and remembers them.
async fn austritt_vorschlagen(l: &mut Lauf<'_>, c: &mut Chat) -> Ergebnis<()> {
    let g = aus_b64(&c.gruppe)?;
    let vorschlaege = l.e.kern.verlassen(&g)?;
    let epoche = l.e.kern.epoche(&g)?;
    let erwartet = l.e.kern.mitglieder(&g)?.len();
    konto::speichern(l.e)?;
    let t: Teilnahme = teilnahme::teilnahme(l.e, &c.gruppe)?;
    for v in vorschlaege {
        let mut a = t.ziel();
        a["epoche"] = json!(epoche);
        a["commit"] = json!(false);
        a["erwartet"] = json!(erwartet);
        a["daten"] = json!(b64(&v));
        a["still"] = json!(true);
        let r = l.relais.anfrage(l.api, l.e, "einwerfen", a).await?;
        if let Some(seq) = r.get("seq").and_then(serde_json::Value::as_u64) {
            c.eigene_seqs.push(seq);
            let n = c.eigene_seqs.len();
            if n > MAX_EIGENE_SEQS {
                c.eigene_seqs.drain(..n - MAX_EIGENE_SEQS);
            }
        }
    }
    let mut e = eintrag(l, &c.gruppe)?;
    e.verlassen = Some(Verlassen {
        zeit: l.jetzt(),
        epoche,
    });
    liste::speichern(&l.e.tresor, e)?;
    l.kontakte_geaendert = true;
    chat_sichern(l, c)
}

/// After every fetch of a group: commit stored proposals of others (a leave), and repeat the
/// own leave proposals if another commit made them void.
pub async fn nach_abholen(l: &mut Lauf<'_>, c: &mut Chat) -> Ergebnis<()> {
    if l.festschreibend.contains(&c.gruppe) || c.beendet || c.gestoert {
        return Ok(());
    }
    let Some(e) = liste::zu_gruppe(&l.e.tresor, &c.gruppe)? else {
        return Ok(());
    };
    l.festschreibend.insert(c.gruppe.clone());
    let r = async {
        if let Some(v) = e.verlassen {
            if l.e.kern.epoche(&aus_b64(&c.gruppe)?)? > v.epoche {
                austritt_vorschlagen(l, c).await?;
            }
            return Ok(());
        }
        if c.vorschlaege && c.offener_commit.is_none() {
            let g = aus_b64(&c.gruppe)?;
            let r = commit_jetzt(
                l,
                c,
                Some(move |x: &mut Entsperrt| {
                    Ok(x.kern
                        .vorschlaege_festschreiben(&g)?
                        .map(|a| (a, Vec::new())))
                }),
            )
            .await?;
            if matches!(r, Commitausgang::Bestaetigt | Commitausgang::NichtFaellig) {
                c.vorschlaege = false;
            }
            chat_sichern(l, c)?;
        }
        Ok(())
    }
    .await;
    l.festschreibend.remove(&c.gruppe);
    r
}

/// Removes a group the user is no longer part of (local state only).
pub fn entfernen(l: &mut Lauf<'_>, gruppe: &str) -> Ergebnis<()> {
    let _ = l.e.kern.gruppe_loeschen(&aus_b64(gruppe)?);
    liste::entfernen(&l.e.tresor, gruppe)?;
    chat_entfernen(l, gruppe)?;
    konto::speichern(l.e)?;
    l.kontakte_geaendert = true;
    Ok(())
}

// ---- views and exports ----

/// Member as shown in the group details.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MitgliedAnsicht {
    /// Contact name for a known account, else the credential username.
    pub name: String,
    /// Account identity (base64url): the id for admin/remove calls.
    pub identitaet: String,
    pub admin: bool,
    pub eigen: bool,
    /// „Du“, „Kontakt · verifiziert“, „Kontakt“ or „Gruppenmitglied“.
    pub marke: String,
    pub zustand: Kontaktzustand,
    /// „Anderes Konto als dein Kontakt“ for a non-contact named like a contact (PC-01).
    pub warnung: Option<String>,
    /// What tapping the member offers (AE-28).
    pub stand: Mitgliedsstand,
    pub geraete: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GruppeAnsicht {
    pub gruppe: String,
    pub name: String,
    pub admin: bool,
    pub mitglieder: Vec<MitgliedAnsicht>,
    /// Own leave requested, waiting for another member's commit.
    pub verlassen: bool,
    pub angelegt_ms: u64,
}

fn gruppe_ansicht(e: &Gruppeneintrag, lage: &Lage) -> GruppeAnsicht {
    let kontakte = lage.kontakte();
    GruppeAnsicht {
        gruppe: e.gruppe.clone(),
        name: e.name.clone(),
        admin: e.admin,
        verlassen: e.verlassen.is_some(),
        angelegt_ms: e.angelegt,
        mitglieder: e
            .mitglieder
            .iter()
            .map(|m| {
                let k = kontakte.iter().find(|k| k.identitaet == m.identitaet);
                let (name, marke, zustand, warnung) = if m.eigen {
                    (
                        m.name.clone(),
                        "Du".into(),
                        Kontaktzustand::Verifiziert,
                        None,
                    )
                } else if let Some(k) = k {
                    let marke = if k.zustand == Kontaktzustand::Verifiziert {
                        "Kontakt · verifiziert"
                    } else {
                        "Kontakt"
                    };
                    (k.name.clone(), marke.into(), k.zustand, None)
                } else {
                    let warnung = kontakte
                        .iter()
                        .any(|k| k.name == m.name)
                        .then(|| crate::nachrichten::ANDERES_KONTO.to_owned());
                    (
                        m.name.clone(),
                        "Gruppenmitglied".into(),
                        Kontaktzustand::Unverifiziert,
                        warnung,
                    )
                };
                MitgliedAnsicht {
                    name,
                    identitaet: m.identitaet.clone(),
                    admin: m.admin,
                    eigen: m.eigen,
                    marke,
                    zustand,
                    warnung,
                    stand: lage.von(m),
                    geraete: m.geraete.len() as u32,
                }
            })
            .collect(),
    }
}

fn kontakte_zu(l: &Lauf<'_>, gruppen: &[String]) -> Ergebnis<Vec<Kontakt>> {
    gruppen
        .iter()
        .map(|g| kontakte::zu_gruppe(&l.e.tresor, g)?.ok_or_else(kontakte::nicht_gefunden))
        .collect()
}

#[uniffi::export(async_runtime = "tokio")]
impl Klient {
    pub async fn gruppen(&self) -> Ergebnis<Vec<GruppeAnsicht>> {
        if self.ist_attrappe() {
            return Ok(Vec::new());
        }
        mit_lauf!(self, l, {
            let lage = Lage::laden(l.e)?;
            Ok(liste::alle(&l.e.tresor)?
                .iter()
                .map(|e| gruppe_ansicht(e, &lage))
                .collect::<Vec<_>>())
        })
    }

    pub async fn gruppe(&self, gruppe: String) -> Ergebnis<GruppeAnsicht> {
        mit_lauf!(self, l, {
            let lage = Lage::laden(l.e)?;
            Ok(gruppe_ansicht(&eintrag(&l, &gruppe)?, &lage))
        })
    }

    /// Creates a group with the contacts `kontakte` (contact ids); this account is admin.
    pub async fn gruppe_anlegen(
        &self,
        name: String,
        kontakte: Vec<String>,
    ) -> Ergebnis<GruppeAnsicht> {
        mit_lauf!(self, l, {
            let k = kontakte_zu(&l, &kontakte)?;
            let e = anlegen(&mut l, &name, &k).await?;
            crate::kontogruppe::abgleichen(&mut l)?;
            let lage = Lage::laden(l.e)?;
            Ok(gruppe_ansicht(&e, &lage))
        })
    }

    pub async fn gruppe_mitglieder_hinzufuegen(
        &self,
        gruppe: String,
        kontakte: Vec<String>,
    ) -> Ergebnis<()> {
        mit_lauf!(self, l, {
            let k = kontakte_zu(&l, &kontakte)?;
            verwalten(&mut l, &gruppe, Aenderung::Hinzufuegen(k)).await
        })
    }

    /// Removes an account (`identitaet` from [`MitgliedAnsicht`]) with all its devices.
    pub async fn gruppe_mitglied_entfernen(
        &self,
        gruppe: String,
        identitaet: String,
    ) -> Ergebnis<()> {
        mit_lauf!(
            self,
            l,
            verwalten(&mut l, &gruppe, Aenderung::Entfernen(identitaet)).await
        )
    }

    pub async fn gruppe_umbenennen(&self, gruppe: String, name: String) -> Ergebnis<()> {
        let n = gruppenname_pruefen(&name)?;
        mit_lauf!(
            self,
            l,
            verwalten(&mut l, &gruppe, Aenderung::Umbenennen(n)).await
        )
    }

    pub async fn gruppe_admin_setzen(
        &self,
        gruppe: String,
        identitaet: String,
        admin: bool,
    ) -> Ergebnis<()> {
        mit_lauf!(
            self,
            l,
            verwalten(&mut l, &gruppe, Aenderung::Admin(identitaet, admin)).await
        )
    }

    pub async fn gruppe_verlassen(&self, gruppe: String) -> Ergebnis<()> {
        mit_lauf!(self, l, {
            verlassen(&mut l, &gruppe).await?;
            crate::kontogruppe::abgleichen(&mut l)?;
            Ok(())
        })
    }

    /// Removes a group that ended or was left (local state only).
    pub async fn gruppe_entfernen(&self, gruppe: String) -> Ergebnis<()> {
        mit_lauf!(self, l, entfernen(&mut l, &gruppe))
    }
}
