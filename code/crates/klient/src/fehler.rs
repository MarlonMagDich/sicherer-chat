//! Errors crossing the UniFFI boundary: a stable kind plus a German text for the user.
//! Texts never contain secrets, server responses or key material.

/// Error of the client core. Every variant carries the German message the UI shows as is.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum KlientFehler {
    /// Stable server error code (`{"fehler": code}`), e.g. `name_vergeben`.
    Server { code: String, text: String },
    /// Server unreachable or the connection broke.
    Netzwerk { text: String },
    /// The store is locked; unlock first.
    Gesperrt { text: String },
    /// Unlock failed (wrong passphrase, cancelled biometric prompt, unknown passkey).
    Entsperren { text: String },
    /// Input the user can fix (name, code, QR, passphrase rules).
    Eingabe { text: String },
    /// Device pairing failed.
    Kopplung { text: String },
    /// Local store or crypto core failed.
    Intern { text: String },
}

/// Result type of the client core.
pub type Ergebnis<T> = Result<T, KlientFehler>;

impl KlientFehler {
    /// The German text for the UI.
    pub fn text(&self) -> &str {
        match self {
            Self::Server { text, .. }
            | Self::Netzwerk { text }
            | Self::Gesperrt { text }
            | Self::Entsperren { text }
            | Self::Eingabe { text }
            | Self::Kopplung { text }
            | Self::Intern { text } => text,
        }
    }

    /// Server error from its stable code.
    pub fn server(code: &str) -> Self {
        if code == "netzwerk" {
            return Self::netzwerk();
        }
        Self::Server {
            code: code.to_owned(),
            text: servertext(code).to_owned(),
        }
    }

    /// Server code, if this is a server error.
    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Server { code, .. } => Some(code),
            _ => None,
        }
    }

    pub fn netzwerk() -> Self {
        Self::Netzwerk {
            text: servertext("netzwerk").to_owned(),
        }
    }

    /// The onion service is unreachable over Tor (BA-20). There is no fallback (D-34); the app
    /// shows „Verbindungsprobleme“ when the bootstrap fails.
    pub fn tor() -> Self {
        Self::Netzwerk {
            text: "Keine Verbindung über Tor. Der Chat-Server ist über das Tor-Netzwerk gerade \
                   nicht erreichbar. Bitte versuche es gleich noch einmal."
                .to_owned(),
        }
    }

    pub fn gesperrt() -> Self {
        Self::Gesperrt {
            text: "Die App ist gesperrt. Bitte zuerst entsperren.".to_owned(),
        }
    }

    pub fn entsperren(text: &str) -> Self {
        Self::Entsperren {
            text: text.to_owned(),
        }
    }

    pub fn eingabe(text: &str) -> Self {
        Self::Eingabe {
            text: text.to_owned(),
        }
    }

    pub fn kopplung(text: &str) -> Self {
        Self::Kopplung {
            text: text.to_owned(),
        }
    }

    /// Internal failure; `was` is for developers only and never shown (no secrets in it).
    pub fn intern(_was: &str) -> Self {
        Self::Intern {
            text: "Ein interner Fehler ist aufgetreten. Bitte versuche es erneut.".to_owned(),
        }
    }
}

impl std::fmt::Display for KlientFehler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.text())
    }
}

impl std::error::Error for KlientFehler {}

impl From<kern::Fehler> for KlientFehler {
    fn from(_: kern::Fehler) -> Self {
        Self::intern("kern")
    }
}

impl From<rusqlite::Error> for KlientFehler {
    fn from(_: rusqlite::Error) -> Self {
        Self::Intern {
            text: "Der lokale Speicher ist nicht lesbar.".to_owned(),
        }
    }
}

/// German texts for the server's stable error codes (port of `web/src/lib/apifehler.ts`).
pub fn servertext(code: &str) -> &'static str {
    match code {
        "ungueltig" => "Die Anfrage war ungültig.",
        "nicht_angemeldet" => "Die Anmeldung ist abgelaufen. Bitte erneut entsperren.",
        "nicht_gefunden" => "Nicht gefunden.",
        "name_vergeben" => "Dieser Benutzername ist schon vergeben.",
        "epoche_veraltet" => "Der Chat hat sich inzwischen geändert. Bitte erneut versuchen.",
        "zu_viele_anfragen" => "Zu viele Anfragen. Bitte warte etwas und versuche es dann erneut.",
        "zu_gross" => "Die Daten sind zu groß.",
        "speicher_voll" => {
            "Der Server hat gerade keinen Speicherplatz frei. Versuche es später erneut."
        }
        "intern" => "Auf dem Server ist ein Fehler aufgetreten. Bitte später erneut versuchen.",
        "anmeldung_fehlgeschlagen" => "Die Anmeldung am Server ist fehlgeschlagen.",
        "signatur_ungueltig" => {
            "Die Anmeldung konnte nicht bestätigt werden. Bitte erneut versuchen."
        }
        "einladung_ungueltig" => "Der Einladungscode ist ungültig, abgelaufen oder schon benutzt.",
        "einladungen_aufgebraucht" => {
            "Du hast schon die höchste Zahl offener Einladungen erstellt."
        }
        "einladungen_monat" => {
            "Du hast in den letzten 30 Tagen schon die höchste Zahl an Einladungen erstellt."
        }
        "code_ungueltig" => "Der Code ist ungültig oder abgelaufen.",
        "kontaktcodes_aufgebraucht" => "Du hast schon zu viele offene Kontaktcodes.",
        "postfach_existiert" => "Dieses Postfach gibt es schon.",
        "zu_viele_schluesselpakete" => "Es liegen schon genug Schlüssel auf dem Server.",
        "netzwerk" => "Der Server ist nicht erreichbar. Bitte prüfe deine Verbindung.",
        "geraet_abgelehnt" => {
            "Das Gerät konnte nicht hinzugefügt werden. Bitte starte die Kopplung neu."
        }
        "geraete_max" => "Dein Konto hat schon die höchste Zahl an Geräten.",
        "attestierung_fehlt" | "attestierung_ungueltig" => {
            "Dieses Gerät konnte nicht als echte App bestätigt werden. Bitte nutze die App aus dem App Store oder Google Play."
        }
        "kanal_belegt" => {
            "Dieser Kopplungscode wurde schon benutzt. Bitte zeige auf dem neuen Gerät einen neuen Code an."
        }
        "eigenes_geraet" => "Dieses Gerät kannst du hier nicht entfernen.",
        "geraet_entfernt" => {
            "Dieses Gerät wurde von einem anderen Gerät deines Kontos entfernt. Bitte lösche die App oder richte sie neu ein."
        }
        _ => "Unbekannter Fehler. Bitte später erneut versuchen.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servercodes_haben_deutsche_texte() {
        let f = KlientFehler::server("name_vergeben");
        assert_eq!(f.code(), Some("name_vergeben"));
        assert_eq!(f.to_string(), "Dieser Benutzername ist schon vergeben.");
        assert!(matches!(
            KlientFehler::server("netzwerk"),
            KlientFehler::Netzwerk { .. }
        ));
        assert!(
            KlientFehler::server("gibt_es_nicht")
                .text()
                .starts_with("Unbekannter Fehler")
        );
    }
}
