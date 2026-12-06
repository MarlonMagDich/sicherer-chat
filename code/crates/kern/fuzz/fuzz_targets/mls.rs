//! MLS messages from the group mailbox (application, proposals, commits) and Welcomes.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|daten: &[u8]| {
    let Some((&wahl, rest)) = daten.split_first() else {
        return;
    };
    let mut u = kern_fuzz::umgebung().lock().unwrap();
    let gruppe = u.gruppe.clone();
    if wahl % 2 == 0 {
        let _ = u.alice.empfangen(&gruppe, rest, wahl % 4 == 0);
    } else if let Ok(id) = u.alice.beitreten(rest) {
        // A Welcome that parses and passes all checks must not shadow the fuzz group.
        assert_ne!(id, gruppe);
        let _ = u.alice.gruppe_loeschen(&id);
    }
});
