//! Server session (port of `api.ts` `anmelden`/`vergessen` and `konto.ts` `geraetAnmelden`):
//! challenge login signed with the device keys, bearer token, forgotten on lock.

use zeroize::{Zeroize, Zeroizing};

use crate::api::Api;
use crate::fehler::Ergebnis;
use crate::sperre::Entsperrt;

/// Bearer token of the current server session (none before login and after lock).
#[derive(Default)]
pub struct Serversitzung {
    token: Option<Zeroizing<String>>,
}

impl Serversitzung {
    pub fn token(&self) -> Option<&str> {
        self.token.as_deref().map(String::as_str)
    }

    pub fn setzen(&mut self, token: String) {
        self.wischen();
        self.token = Some(Zeroizing::new(token));
    }

    /// Overwrites and forgets the token.
    pub fn wischen(&mut self) {
        if let Some(t) = self.token.as_mut() {
            t.zeroize();
        }
        self.token = None;
    }
}

/// Challenge login (`POST /api/herausforderung`, `POST /api/anmeldung`): the device signs
/// `"sicherer-chat/anmeldung/v1\0" ‖ challenge` with Ed25519 and the account ML-DSA-65 key.
pub async fn anmelden(api: &Api, e: &mut Entsperrt) -> Ergebnis<()> {
    let token = match anmelden_mit(api, &e.kern).await {
        Ok(t) => t,
        Err(f) => {
            // Removed from another own device with a wipe command (BA-21 T06): only a command
            // signed by this account for this device counts.
            if let Some(b) = api.loeschbefehl_nehmen()
                && e.kern.loeschbefehl_pruefen(&b).is_ok()
            {
                e.fernloeschen = true;
            }
            return Err(f);
        }
    };
    e.server.setzen(token);
    Ok(())
}

/// Login with a crypto session that is not (yet) part of an unlocked store.
pub async fn anmelden_mit(api: &Api, kern: &kern::sitzung::Sitzung) -> Ergebnis<String> {
    let h = api.herausforderung().await?;
    let (ed25519, _) = kern.serverschluessel();
    let sig = kern.anmeldung_signieren(&h)?;
    api.anmelden(&ed25519, &h, &sig).await
}
