//! Passphrase rules, a rough strength hint and the generator for new accounts (port of
//! `web/src/lib/passphrase.ts`, BA-16 T06, PC-05, PC2-01).

use std::collections::HashSet;

use crate::fehler::{Ergebnis, KlientFehler};
use crate::woerter::WOERTER;

pub const MINDESTLAENGE: usize = 12;
/// Lowest accepted strength for a new passphrase: „Brauchbar“.
pub const MINDESTSTUFE: u8 = 2;
/// Words in a generated passphrase: 12 capitalised words plus one number.
pub const VORSCHLAG_WOERTER: usize = 12;

/// Strength hint for the UI.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Staerke {
    /// 0 = too short, 1 = weak, 2 = okay, 3 = strong.
    pub stufe: u8,
    pub text: String,
}

/// Generated passphrase.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Vorschlag {
    /// The 12 words in order (the number is not counted).
    pub woerter: Vec<String>,
    /// Two-digit number 10–99.
    pub zahl: String,
    /// Text the account is created with: words and number separated by spaces.
    pub text: String,
}

/// Very common passwords and parts (lower case); each hit counts ~10 bits.
const HAEUFIG: &[&str] = &[
    "passwort",
    "password",
    "kennwort",
    "geheim",
    "secret",
    "qwertz",
    "qwerty",
    "asdf",
    "yxcv",
    "zxcv",
    "123456",
    "234567",
    "345678",
    "456789",
    "987654",
    "654321",
    "111111",
    "000000",
    "abcdef",
    "abc123",
    "hallo",
    "hello",
    "willkommen",
    "welcome",
    "letmein",
    "iloveyou",
    "ichliebedich",
    "schatz",
    "liebe",
    "love",
    "admin",
    "master",
    "login",
    "test",
    "sommer",
    "summer",
    "winter",
    "fussball",
    "football",
    "monkey",
    "dragon",
    "sunshine",
    "princess",
    "shadow",
    "baseball",
    "superman",
    "batman",
    "pokemon",
    "schalke",
    "bayern",
    "borussia",
    "dortmund",
    "deutschland",
    "germany",
    "sicherer",
    "chat",
];
const BITS_PRO_TREFFER: f64 = 10.0;
const BITS_PRO_WORT: f64 = 15.0;
const ZEICHEN_PRO_WORT: usize = 6;

fn klein(c: char) -> bool {
    c.is_ascii_lowercase() || "äöüß".contains(c)
}

fn gross(c: char) -> bool {
    c.is_ascii_uppercase() || "ÄÖÜ".contains(c)
}

fn buchstabe(c: char) -> bool {
    klein(c) || gross(c)
}

/// Rough entropy estimate from length and character classes, minus repetition.
fn bits(p: &[char]) -> f64 {
    let mut vorrat = 0;
    if p.iter().any(|&c| klein(c)) {
        vorrat += 26;
    }
    if p.iter().any(|&c| gross(c)) {
        vorrat += 26;
    }
    if p.iter().any(char::is_ascii_digit) {
        vorrat += 10;
    }
    if p.iter()
        .any(|&c| !buchstabe(c) && !c.is_ascii_digit() && !c.is_whitespace())
    {
        vorrat += 32;
    }
    if p.iter().any(|c| c.is_whitespace()) {
        vorrat += 1;
    }
    let verschieden = p.iter().collect::<HashSet<_>>().len();
    let laenge = p.len().min(verschieden * 3) as f64;
    (laenge * f64::from(vorrat.max(2)).log2()).min(wort_bits(p))
}

/// Estimate as if letter runs were dictionary words (PC2-01).
fn wort_bits(p: &[char]) -> f64 {
    let mut b = 0.0;
    let mut i = 0;
    while i < p.len() {
        let c = p[i];
        let art = |x: char| -> u8 {
            if buchstabe(x) {
                0
            } else if x.is_ascii_digit() {
                1
            } else if x.is_whitespace() {
                2
            } else {
                3
            }
        };
        let a = art(c);
        let mut j = i + 1;
        if a != 3 {
            while j < p.len() && art(p[j]) == a {
                j += 1;
            }
        }
        let t = &p[i..j];
        b += match a {
            1 => {
                let jahr =
                    t.len() == 4 && ((t[0] == '1' && t[1] == '9') || (t[0] == '2' && t[1] == '0'));
                if jahr {
                    7.0
                } else {
                    t.len() as f64 * 10f64.log2()
                }
            }
            2 => 1.0,
            3 => 5.0,
            _ => {
                let g = t.iter().filter(|&&x| gross(x)).count();
                let gemischt = g > 0 && g < t.len();
                let verschieden = t
                    .iter()
                    .flat_map(|c| c.to_lowercase())
                    .collect::<HashSet<_>>()
                    .len();
                let laenge = t.len().min(verschieden * 3);
                let zufaellig = laenge as f64 * if gemischt { 52f64 } else { 26f64 }.log2();
                let woerter =
                    laenge.div_ceil(ZEICHEN_PRO_WORT) as f64 * BITS_PRO_WORT + g.min(2) as f64;
                woerter.min(zufaellig)
            }
        };
        i = j;
    }
    b
}

/// Removes common passwords (case-insensitive, left to right); returns rest and hit count.
fn haeufige_entfernen(p: &[char]) -> (Vec<char>, usize) {
    let mut rest = p.to_vec();
    let mut treffer = 0;
    for w in HAEUFIG {
        let w: Vec<char> = w.chars().collect();
        let mut aus = Vec::with_capacity(rest.len());
        let mut i = 0;
        while i < rest.len() {
            if i + w.len() <= rest.len()
                && rest[i..i + w.len()]
                    .iter()
                    .zip(&w)
                    .all(|(a, b)| a.to_ascii_lowercase() == *b)
            {
                treffer += 1;
                i += w.len();
            } else {
                aus.push(rest[i]);
                i += 1;
            }
        }
        rest = aus;
    }
    (rest, treffer)
}

/// Strength hint (German text for the UI).
#[uniffi::export]
pub fn passphrase_staerke(passphrase: &str) -> Staerke {
    let p: Vec<char> = passphrase.chars().collect();
    let s = |stufe: u8, text: &str| Staerke {
        stufe,
        text: text.to_owned(),
    };
    if p.len() < MINDESTLAENGE {
        return Staerke {
            stufe: 0,
            text: format!("Mindestens {MINDESTLAENGE} Zeichen."),
        };
    }
    let (rest, treffer) = haeufige_entfernen(&p);
    let b = bits(&rest) + treffer as f64 * BITS_PRO_TREFFER;
    if b < 60.0 && treffer > 0 {
        s(
            1,
            "Schwach – enthält ein häufiges Passwort. Nimm mehrere zufällige Wörter.",
        )
    } else if b < 60.0 {
        s(1, "Schwach – nimm mehrere zufällige Wörter.")
    } else if b < 80.0 {
        s(2, "Brauchbar – ein weiteres Wort macht sie stark.")
    } else {
        s(3, "Stark.")
    }
}

/// Username rule of the server: `[a-z0-9_.]{3,32}`.
#[uniffi::export]
pub fn name_gueltig(name: &str) -> bool {
    (3..=32).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
}

/// Checks a new passphrase against the minimum strength.
pub fn pruefen(passphrase: &str) -> Ergebnis<()> {
    let s = passphrase_staerke(passphrase);
    if s.stufe < MINDESTSTUFE {
        return Err(KlientFehler::Eingabe { text: s.text });
    }
    Ok(())
}

/// True if `passphrase` has the generator format (AE-19): 12 words from the list and one number
/// 10–99, separated by single spaces.
#[uniffi::export]
pub fn passphrase_generiert(passphrase: &str) -> bool {
    let teile: Vec<&str> = passphrase.split(' ').collect();
    let zahlen = teile
        .iter()
        .filter(|t| t.len() == 2 && t.parse::<u32>().is_ok_and(|n| (10..=99).contains(&n)))
        .count();
    teile.len() == VORSCHLAG_WOERTER + 1
        && zahlen == 1
        && teile
            .iter()
            .filter(|t| !t.starts_with(|c: char| c.is_ascii_digit()))
            .all(|t| WOERTER.contains(t))
}

/// New passphrase or emergency passphrase: only generated ones are accepted (AE-19).
pub fn generiert_pruefen(passphrase: &str) -> Ergebnis<()> {
    if passphrase_generiert(passphrase) {
        Ok(())
    } else {
        Err(KlientFehler::eingabe(
            "Bitte verwende eine erzeugte Passphrase aus 12 Wörtern und einer Zahl.",
        ))
    }
}

/// Uniform integer in [0, n) (rejection sampling, no modulo bias).
pub fn zufalls_zahl(n: u32, quelle: &mut dyn FnMut() -> u32) -> u32 {
    assert!(n >= 1);
    let grenze = (1u64 << 32) - (1u64 << 32) % u64::from(n);
    loop {
        let x = quelle();
        if u64::from(x) < grenze {
            return x % n;
        }
    }
}

fn os_zufall() -> u32 {
    let mut b = [0u8; 4];
    getrandom::fill(&mut b).expect("OS-Zufall");
    u32::from_le_bytes(b)
}

/// Generator with an injectable random source (tests).
pub fn erzeugen_mit(quelle: &mut dyn FnMut() -> u32) -> Vorschlag {
    let woerter: Vec<String> = (0..VORSCHLAG_WOERTER)
        .map(|_| WOERTER[zufalls_zahl(WOERTER.len() as u32, quelle) as usize].to_owned())
        .collect();
    let zahl = (10 + zufalls_zahl(90, quelle)).to_string();
    let mut teile = woerter.clone();
    teile.insert(
        zufalls_zahl(VORSCHLAG_WOERTER as u32 + 1, quelle) as usize,
        zahl.clone(),
    );
    Vorschlag {
        woerter,
        zahl,
        text: teile.join(" "),
    }
}

/// New passphrase: 12 words from the German list (≈ 9.4 bits each) and a number 10–99 at a
/// random position (≈ 10 bits more). Words may repeat, as in Diceware.
#[uniffi::export]
pub fn passphrase_erzeugen() -> Vorschlag {
    erzeugen_mit(&mut os_zufall)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staerke_wie_im_web() {
        assert_eq!(passphrase_staerke("kurz").stufe, 0);
        assert_eq!(passphrase_staerke("kurz").text, "Mindestens 12 Zeichen.");
        assert_eq!(passphrase_staerke("passwort1234").stufe, 1);
        assert!(
            passphrase_staerke("Passwort12345678")
                .text
                .contains("häufiges Passwort")
        );
        assert_eq!(passphrase_staerke("aaaaaaaaaaaaaaaaaaaa").stufe, 1);
        assert_eq!(passphrase_staerke("Sonnenblume1985").stufe, 1);
        assert_eq!(passphrase_staerke("Adler Brot Kerze Fluss").stufe, 2);
        assert_eq!(
            passphrase_staerke("Adler Brot Kerze Fluss Tanne Mond").stufe,
            3
        );
        assert!(pruefen("Adler Brot Kerze Fluss").is_ok());
        assert!(matches!(
            pruefen("passwort1234"),
            Err(KlientFehler::Eingabe { .. })
        ));
    }

    #[test]
    fn namen() {
        assert!(name_gueltig("anna.b_1"));
        assert!(!name_gueltig("an"));
        assert!(!name_gueltig("Anna"));
        assert!(!name_gueltig("anna!"));
        assert!(!name_gueltig(&"a".repeat(33)));
    }

    #[test]
    fn vorschlag() {
        let v = passphrase_erzeugen();
        assert_eq!(v.woerter.len(), 12);
        let n: u32 = v.zahl.parse().unwrap();
        assert!((10..=99).contains(&n));
        assert_eq!(v.text.split(' ').count(), 13);
        assert_eq!(passphrase_staerke(&v.text).stufe, 3);
        // Deterministic source: all zero → first word 12 times, 10 at the front.
        let v = erzeugen_mit(&mut || 0);
        assert_eq!(v.text, format!("10 {}", [WOERTER[0]; 12].join(" ")));
        // Rejection sampling: values above the last full block are drawn again.
        let mut folge = [u32::MAX, 5].into_iter();
        assert_eq!(zufalls_zahl(3, &mut || folge.next().unwrap()), 2);
    }

    #[test]
    fn nur_erzeugte() {
        for _ in 0..50 {
            assert!(generiert_pruefen(&passphrase_erzeugen().text).is_ok());
        }
        let v = erzeugen_mit(&mut || 0);
        assert!(passphrase_generiert(&v.text));
        for falsch in [
            "",
            "Adler Brot Kerze Fluss Tanne Mond",
            &v.text.replacen("10", "09", 1),
            &v.text.replacen("10", "100", 1),
            &v.text.replacen("10", WOERTER[1], 1),
            &format!("{} 11", v.text),
            &format!(" {}", v.text),
            &v.text.replacen(' ', "  ", 1),
            &v.text.replacen(WOERTER[0], "Quatsch", 1),
            &v.text.to_lowercase(),
        ] {
            assert!(!passphrase_generiert(falsch), "{falsch:?}");
            assert!(matches!(
                generiert_pruefen(falsch),
                Err(KlientFehler::Eingabe { .. })
            ));
        }
    }
}
