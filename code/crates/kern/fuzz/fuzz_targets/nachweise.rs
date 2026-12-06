//! Server-supplied identities: key packages (credential + co-signature), inbox-key
//! certificates, account identities (safety number), linking QR codes.
#![no_main]

use kern::umschlag::Art;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|daten: &[u8]| {
    let Some((&wahl, rest)) = daten.split_first() else {
        return;
    };
    let u = kern_fuzz::umgebung().lock().unwrap();
    match wahl % 5 {
        0 => {
            let _ = u.alice.paket_info(rest);
        }
        1 => {
            let _ = u.alice.ausweis_geraet(rest);
        }
        2 => {
            let _ = u.alice.sicherheitsnummer(rest);
        }
        3 => {
            let _ = u.alice.kopplung_verschliessen(rest, b"x");
        }
        _ => {
            let id = u.bob.identitaet().unwrap();
            let _ = u.alice.verschliessen(rest, &id, Art::Welcome, b"x");
        }
    }
});
