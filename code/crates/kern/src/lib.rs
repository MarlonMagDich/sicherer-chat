//! Protocol core of Sicherer Chat: OpenMLS (suite 0x004E) plus hybrid identities,
//! padding, sender-less envelopes and safety numbers. Own code only composes (D-15, D-19).

pub mod anbieter;
pub mod fehler;
pub mod gate;
pub mod gruppe;
pub mod identitaet;
pub mod nachricht;
pub mod polster;
pub mod postfach;
pub mod schluesselpakete;
pub mod sicherheitsnummer;
pub mod umschlag;

pub use anbieter::{Anbieter, SUITE, VERSION};
pub use fehler::{Ergebnis, Fehler};

#[cfg(target_arch = "wasm32")]
mod wasm {
    use wasm_bindgen::prelude::*;

    /// Runs the gate scenario and returns its summary.
    #[wasm_bindgen(js_name = gateRundlauf)]
    pub fn gate_rundlauf() -> Result<String, JsError> {
        crate::gate::rundlauf()
            .map(|b| b.zusammenfassung())
            .map_err(|e| JsError::new(&e))
    }
}
