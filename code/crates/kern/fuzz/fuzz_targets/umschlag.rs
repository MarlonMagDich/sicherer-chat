//! Sender-less X-Wing envelopes into the device inbox (Welcome, contact request, linking).
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|daten: &[u8]| {
    let u = kern_fuzz::umgebung().lock().unwrap();
    let _ = u.alice.oeffnen(daten);
});
