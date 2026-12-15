//! Invite codes: canonical form, creating and redeeming.

use super::*;

/// Canonical contact code (case, dashes, spaces, o/0 and i/l/1 forgiven).
pub fn code_normal(code: &str) -> String {
    code.to_lowercase()
        .chars()
        .filter(|c| *c != '-' && !c.is_whitespace())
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
    let v = api
        .mit(
            e,
            Methode::Post,
            "/api/kontaktcodes/einloesen",
            Some(&json!({ "code": code.trim() })),
        )
        .await?;
    let name = feld(&v, "name")?.to_owned();
    let o = Aufbau {
        geheimnis: code.trim().as_bytes().to_vec(),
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
    }
}
