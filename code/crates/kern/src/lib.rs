//! Protocol core of Sicherer Chat. BA-02: gate spike only (libsignal PQXDH + SPQR round trip).

pub mod spike;

#[cfg(target_arch = "wasm32")]
mod wasm {
    use wasm_bindgen::prelude::*;

    /// Runs the gate round trip; `jetzt_ms` is the current time in ms (wasm has no clock).
    #[wasm_bindgen(js_name = spikeRundlauf)]
    pub fn spike_rundlauf(jetzt_ms: f64) -> Result<String, JsError> {
        crate::spike::rundlauf(jetzt_ms as u64)
            .map(|b| b.zusammenfassung())
            .map_err(|e| JsError::new(&e))
    }
}
