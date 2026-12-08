//! Server session (port of `api.ts` `anmelden`/`vergessen` and `konto.ts` `geraetAnmelden`):
//! challenge login signed with the device keys, bearer token, forgotten on lock.

use zeroize::{Zeroize, Zeroizing};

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
