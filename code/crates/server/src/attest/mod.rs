//! Device attestation at registration and pairing (BA-21, D-27).

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;

use crate::{Fehler, Zustand, hash};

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

/// Attestation the app sends with registration (`POST /api/konto`) and pairing
/// (`POST /api/geraete`) as field `attestierung`.
#[derive(Debug, Clone, Deserialize)]
pub struct Nachweis {
    /// `apple` (App Attest object, base64) or `google` (Play Integrity token).
    pub art: String,
    pub daten: String,
    /// The app's own jailbreak/root checks found something (BA-23/BA-25). Can only lower the
    /// level, never raise it.
    #[serde(default)]
    pub warnung: bool,
}

pub type Zukunft<'a> = Pin<Box<dyn Future<Output = Result<Stufe, &'static str>> + Send + 'a>>;

/// Verifies a [`Nachweis`] for the SHA-256 of the signed registration/pairing message.
pub trait Pruefer: Send + Sync + std::fmt::Debug {
    fn pruefen<'a>(&'a self, n: &'a Nachweis, nachricht: [u8; 32], jetzt: u64) -> Zukunft<'a>;
}

/// The real verifier: App Attest against Apple's root, Play Integrity through Google.
#[derive(Debug, Default)]
pub struct Echt {
    /// `CHAT_APPLE_APPS`: accepted app ids `TEAMID.bundle` (comma separated); empty = iOS off.
    pub apple_apps: Vec<String>,
    /// `CHAT_APPLE_ENTWICKLUNG=an`: accept development builds (level „Gerät mit Warnung“).
    pub apple_entwicklung: bool,
    /// Play Integrity (`CHAT_PLAY_INTEGRITY_DIENSTKONTO` + `CHAT_ANDROID_PAKET`); `None` =
    /// Android off.
    pub google: Option<google::PlayIntegrity>,
}

impl Pruefer for Echt {
    fn pruefen<'a>(&'a self, n: &'a Nachweis, nachricht: [u8; 32], jetzt: u64) -> Zukunft<'a> {
        Box::pin(async move {
            match n.art.as_str() {
                "apple" => {
                    if self.apple_apps.is_empty() || n.daten.len() > apple::MAX_OBJEKT * 2 {
                        return Err("apple");
                    }
                    let objekt = STANDARD.decode(&n.daten).map_err(|_| "base64")?;
                    let b = apple::pruefen(
                        &objekt,
                        &nachricht,
                        jetzt,
                        &apple::Regeln {
                            apps: &self.apple_apps,
                            entwicklung: self.apple_entwicklung,
                            wurzel: apple::WURZEL,
                        },
                    )?;
                    Ok(if b.entwicklung {
                        Stufe::Warnung
                    } else {
                        Stufe::Geprueft
                    })
                }
                "google" => match &self.google {
                    Some(g) => g.pruefen(&n.daten, &nachricht, jetzt * 1000).await,
                    None => Err("google"),
                },
                _ => Err("art"),
            }
        })
    }
}

/// Checks the attestation of a new device whose signed message is `nachricht`.
///
/// Enforcement on (`CHAT_ATTESTIERUNG=pflicht`): missing → `attestierung_fehlt`, invalid →
/// `attestierung_ungueltig`. Off (rollback switch): accepted without; a sent attestation is
/// still checked, and only a valid one gives a level. The level is the only thing kept.
pub async fn geraet_pruefen(
    z: &Zustand,
    n: Option<&Nachweis>,
    nachricht: &[u8],
) -> Result<Option<Stufe>, Fehler> {
    let pflicht = z.konfig.attestierung;
    let Some(n) = n else {
        return if pflicht {
            Err(Fehler::Abgelehnt("attestierung_fehlt"))
        } else {
            Ok(None)
        };
    };
    match z
        .konfig
        .pruefer
        .pruefen(n, hash(nachricht), z.jetzt())
        .await
    {
        Ok(s) => Ok(Some(if n.warnung { Stufe::Warnung } else { s })),
        Err(grund) => {
            tracing::info!(art = %n.art.chars().take(10).collect::<String>(), grund, "attestation refused");
            if pflicht {
                Err(Fehler::Abgelehnt("attestierung_ungueltig"))
            } else {
                Ok(None)
            }
        }
    }
}

/// Default verifier (nothing configured: refuses everything).
pub fn standard() -> Arc<dyn Pruefer> {
    Arc::new(Echt::default())
}
