//! Invite links (FE-15): `https://chat.marlonmagdich.de/einladung#kontakt=CODE` (contact) and
//! `#einladung=CODE` (registration). The code stays in the fragment, which no browser sends to
//! the server. Also read: the old form on the start page (`/#kontakt=…`) and the page's
//! „In der App öffnen“ links: Android `mmdchat://einladung/kontakt/CODE` (bound to our package),
//! iPhone a Universal Link on a second own host (another app could claim the scheme there).

use crate::beziehung::code_normal;

const SEITE: &str = "https://chat.marlonmagdich.de";
/// Same as `UEBERGABE_HOST` in the server.
const UEBERGABE: &str = "https://chat-app.marlonmagdich.de/einladung#";
const SCHEMA: &str = "mmdchat://einladung/";
const ALPHABET: &str = "0123456789abcdefghjkmnpqrstvwxyz";

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Einladungsart {
    /// Contact code: add the sender as a contact.
    Kontakt,
    /// Registration invite: create an account.
    Konto,
}

impl Einladungsart {
    fn schluessel(self) -> &'static str {
        match self {
            Self::Kontakt => "kontakt",
            Self::Konto => "einladung",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Einladungslink {
    pub art: Einladungsart,
    pub code: String,
    pub ablauf_ms: u64,
}

/// End of validity in ms: the first 4 of the code's bytes are the expiry hour (server
/// `einladungen::erzeugen`). None = not a code.
pub(crate) fn ablauf_ms(code: &str) -> Option<u64> {
    let c = code_normal(code);
    // 15 bytes (older codes) or 20 bytes in base32.
    if !matches!(c.len(), 24 | 32) {
        return None;
    }
    let werte = c
        .chars()
        .map(|z| ALPHABET.find(z).map(|w| w as u64))
        .collect::<Option<Vec<_>>>()?;
    // 7 characters = 35 bits, the hour is the first 32.
    let stunde = werte[..7].iter().fold(0u64, |a, w| (a << 5) | w) >> 3;
    Some(stunde * 3_600_000)
}

/// Link to share for a code.
#[uniffi::export]
pub fn einladungslink_bauen(art: Einladungsart, code: String) -> String {
    format!("{SEITE}/einladung#{}={code}", art.schluessel())
}

/// Reads a link the system handed to the app; None for anything else. Expired codes are
/// returned too, the app says so.
#[uniffi::export]
pub fn einladungslink_lesen(text: String) -> Option<Einladungslink> {
    let t = text.trim();
    let rest = if let Some(r) = t.strip_prefix(SCHEMA) {
        r.replacen('/', "=", 1)
    } else if let Some(r) = t.strip_prefix(UEBERGABE) {
        r.to_owned()
    } else {
        let (pfad, teil) = t.strip_prefix(SEITE)?.split_once('#')?;
        if !matches!(pfad, "" | "/" | "/einladung") {
            return None;
        }
        teil.to_owned()
    };
    let (schluessel, code) = rest.split_once('=')?;
    let art = [Einladungsart::Kontakt, Einladungsart::Konto]
        .into_iter()
        .find(|a| a.schluessel() == schluessel)?;
    Some(Einladungslink {
        art,
        code: code.to_owned(),
        ablauf_ms: ablauf_ms(code)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Hour 0x00079f80 = 499584.
    const CODE: &str = "003s-z000-0000-0000-0000-0000-0000-0000";

    #[test]
    fn neue_und_alte_links() {
        let ablauf = ablauf_ms(CODE).unwrap();
        assert_eq!(ablauf, 499_584 * 3_600_000);
        for (link, art) in [
            (
                format!("https://chat-app.marlonmagdich.de/einladung#kontakt={CODE}"),
                Einladungsart::Kontakt,
            ),
            (
                format!("{SEITE}/einladung#kontakt={CODE}"),
                Einladungsart::Kontakt,
            ),
            (format!("{SEITE}/#kontakt={CODE}"), Einladungsart::Kontakt),
            (format!("{SEITE}/#einladung={CODE}"), Einladungsart::Konto),
            (
                format!("mmdchat://einladung/kontakt/{CODE}"),
                Einladungsart::Kontakt,
            ),
            (
                format!("mmdchat://einladung/einladung/{CODE}"),
                Einladungsart::Konto,
            ),
        ] {
            let l = einladungslink_lesen(link.clone()).expect(&link);
            assert_eq!(
                (l.art, l.code.as_str(), l.ablauf_ms),
                (art, CODE, ablauf),
                "{link}"
            );
        }
        for art in [Einladungsart::Kontakt, Einladungsart::Konto] {
            let l = einladungslink_lesen(einladungslink_bauen(art, CODE.into())).unwrap();
            assert_eq!(l.art, art);
        }
    }

    #[test]
    fn fremdes_wird_abgelehnt() {
        for link in [
            format!("{SEITE}/"),
            format!("{SEITE}/impressum#kontakt={CODE}"),
            format!("{SEITE}/einladung#kontakt="),
            format!("{SEITE}/einladung#kontakt=<script>"),
            format!("{SEITE}/einladung#anders={CODE}"),
            format!("{SEITE}/einladung?kontakt={CODE}"),
            format!("{SEITE}.example.com/einladung#kontakt={CODE}"),
            format!("http://chat.marlonmagdich.de/einladung#kontakt={CODE}"),
        ] {
            assert_eq!(einladungslink_lesen(link.clone()), None, "{link}");
        }
    }
}
