//! Invite codes: canonical form, creating and redeeming.

use unicode_normalization::UnicodeNormalization;

use super::*;

/// Dash-like characters a pasted or auto-corrected code may contain (R-34): hyphen, non-breaking
/// hyphen, figure dash, en/em dash, horizontal bar, minus sign, small and fullwidth hyphen-minus.
pub fn ist_strich(c: char) -> bool {
    matches!(
        c,
        '-' | '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{FE63}' | '\u{FF0D}'
    )
}

/// Invisible characters copied along with a code (soft hyphen, zero-width space/joiners, BOM).
fn ist_unsichtbar(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}' | '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}'
    )
}

/// Canonical contact code: NFKC (fullwidth letters/digits), every dash variant and all
/// whitespace and invisible characters removed, case and o/0, i/l/1 forgiven (R-34).
pub fn code_normal(code: &str) -> String {
    code.nfkc()
        .filter(|&c| !ist_strich(c) && !c.is_whitespace() && !ist_unsichtbar(c))
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'o' => '0',
            'i' | 'l' => '1',
            c => c,
        })
        .collect()
}

/// Creates a contact invite code on the server and remembers it locally.
pub async fn code_erstellen(api: &Api, e: &mut Entsperrt) -> Ergebnis<String> {
    let v = api.mit(e, Methode::Post, "/api/kontaktcodes", None).await?;
    let code = feld(&v, "code")?.to_owned();
    let mut l = lokal_lesen(e)?;
    l.codes.push(Befristet {
        wert: code_normal(&code),
        bis: jetzt_ms() + CODE_GUELTIG_MS,
    });
    lokal_schreiben(e, &l)?;
    Ok(code)
}

/// Redeems an invite code and sets up the relationship with its creator.
pub async fn code_einloesen(
    api: &Api,
    relais: &Relais,
    e: &mut Entsperrt,
    code: &str,
) -> Ergebnis<Kontakt> {
    let code = code_normal(code);
    if code.is_empty() {
        return Err(fehler("Bitte gib einen Code ein."));
    }
    // FE-15: checked here, the server would use the own code up.
    if lokal_lesen(e)?.codes.iter().any(|c| c.wert == code) {
        return Err(fehler(
            "Das ist dein eigener Code. Schick ihn der Person, die du hinzufügen möchtest.",
        ));
    }
    let v = api
        .mit(
            e,
            Methode::Post,
            "/api/kontaktcodes/einloesen",
            Some(&json!({ "code": code })),
        )
        .await
        .map_err(|f| ungueltig_erklaeren(f, &code))?;
    let name = feld(&v, "name")?.to_owned();
    let o = Aufbau {
        geheimnis: code.into_bytes(),
        ..Aufbau::default()
    };
    aufbauen(api, relais, e, &name, Weg::Code, o).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_normalform() {
        assert_eq!(code_normal("AbcD-oIl 1"), "abcd0111");
        // Pasted or auto-corrected dashes (minus sign, en/em dash, …) and odd spaces.
        for code in [
            "ab12\u{2212}cd34\u{2212}ef56",
            "ab12\u{2013}cd34\u{2014}ef56",
            "ab12\u{2010}cd34\u{2011}ef56",
            "ab12\u{2012}cd34\u{2015}ef56",
            "ab12\u{FE63}cd34\u{FF0D}ef56",
            " ab12 - cd34\u{00A0}\u{2009}ef56\n",
            "\u{FEFF}ab12-\u{200B}cd34-\u{00AD}ef56",
            "\u{FF21}\u{FF22}\u{FF11}\u{FF12}-CD34-EF56",
        ] {
            assert_eq!(code_normal(code), "ab12cd34ef56", "{code:?}");
        }
        assert!(
            "-\u{2010}\u{2011}\u{2012}\u{2013}\u{2014}\u{2015}\u{2212}\u{FE63}\u{FF0D}"
                .chars()
                .all(ist_strich)
        );
        assert_eq!(code_normal(" \u{2013} "), "");
    }
}

/// The server only says „invalid“; the expiry hour inside the code tells expired from used (FE-15).
fn ungueltig_erklaeren(f: KlientFehler, code: &str) -> KlientFehler {
    match f {
        KlientFehler::Server { code: c, .. } if c == "code_ungueltig" => {
            let text = match crate::einladungslink::ablauf_ms(code) {
                None => "Das ist kein gültiger Kontaktcode. Prüfe, ob er vollständig ist.",
                Some(bis) if bis <= jetzt_ms() => {
                    "Dieser Code ist abgelaufen. Bitte deinen Kontakt um einen neuen."
                }
                Some(_) => "Dieser Code wurde schon benutzt. Bitte deinen Kontakt um einen neuen.",
            };
            KlientFehler::Server {
                code: c,
                text: text.into(),
            }
        }
        f => f,
    }
}
