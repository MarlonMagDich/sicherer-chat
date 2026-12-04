//! Protocol core of Sicherer Chat. BA-02: OpenMLS gate only (suite 0x004E + ML-DSA-65).

pub mod gate;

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
