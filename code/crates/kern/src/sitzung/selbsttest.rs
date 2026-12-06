//! Self-test of the crypto core for the start page.

use super::Sitzung;
use crate::anbieter::SUITE_ID;
use crate::fehler::{Ergebnis, Fehler};
use crate::nachricht::Empfangen;
use crate::umschlag::Art;

/// Self-test for the start page: two sessions, Welcome in an envelope, messages both ways,
/// Update commit, equal mailboxes and safety numbers, state export/import.
pub fn selbsttest() -> Ergebnis<String> {
    let mut a = Sitzung::neu("alice")?;
    let mut b = Sitzung::neu("bob")?;
    let id = a.gruppe_erstellen()?;
    let paket = b.schluesselpakete(1)?.remove(0);
    let aus = a.hinzufuegen(&id, &[&paket])?;
    a.bestaetigt(&id)?;
    let welcome = aus.welcome.ok_or(Fehler::Regel("no welcome"))?;
    let u = a.verschliessen(
        &b.postfachausweis()?,
        &b.identitaet()?,
        Art::Welcome,
        &welcome,
    )?;
    let (_, w) = b.oeffnen(&u)?;
    b.beitreten(&w)?;
    let m = a.senden(&id, "Hallo Bob".as_bytes())?;
    let erwartet = |e: Empfangen, t: &[u8]| match e {
        Empfangen::Nachricht { daten, .. } if daten == t => Ok(()),
        _ => Err(Fehler::Regel("self-test message")),
    };
    erwartet(b.empfangen(&id, &m, false)?, b"Hallo Bob")?;
    let up = b.aktualisieren(&id)?;
    b.bestaetigt(&id)?;
    a.empfangen(&id, &up.commit, true)?;
    let mut b = Sitzung::importieren(&b.exportieren()?)?;
    let m = b.senden(&id, "Hallo Alice".as_bytes())?;
    erwartet(a.empfangen(&id, &m, false)?, b"Hallo Alice")?;
    if a.postfach(&id)?.id != b.postfach(&id)?.id
        || a.sicherheitsnummer(&b.identitaet()?)? != b.sicherheitsnummer(&a.identitaet()?)?
    {
        return Err(Fehler::Regel("self-test mailbox or safety number"));
    }
    Ok(format!(
        "ok: suite 0x{SUITE_ID:04X}, epoch {}, 2 members, envelope, safety number",
        a.epoche(&id)?
    ))
}
