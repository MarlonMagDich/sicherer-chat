//! Padded frames and the group-info extension (pure parsers).
#![no_main]

use kern::gruppeninfo::Gruppeninfo;
use kern::polster;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|daten: &[u8]| {
    if let Ok(innen) = polster::entpolstern(daten) {
        // A frame that parses must round-trip to the same size bucket.
        assert_eq!(polster::polstern(&innen).unwrap().len(), daten.len());
    }
    let _ = Gruppeninfo::lesen(daten);
});
