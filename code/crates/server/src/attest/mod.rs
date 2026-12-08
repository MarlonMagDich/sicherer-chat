//! Device attestation at registration and pairing (BA-21, D-27).

pub mod apple;
pub mod google;

/// Level of an attested device, shown to contacts per account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stufe {
    /// „App (geprüft)“: genuine app on an intact device.
    Geprueft,
    /// „Gerät mit Warnung“: genuine app, device integrity not confirmed (root/jailbreak,
    /// emulator, development build).
    Warnung,
}

impl Stufe {
    /// Value in the device record and the API.
    pub fn text(self) -> &'static str {
        match self {
            Stufe::Geprueft => "app",
            Stufe::Warnung => "warnung",
        }
    }

    pub fn lesen(s: &str) -> Option<Self> {
        match s {
            "app" => Some(Stufe::Geprueft),
            "warnung" => Some(Stufe::Warnung),
            _ => None,
        }
    }
}
