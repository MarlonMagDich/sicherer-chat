//! One WebSocket text command (`einwerfen`, `abholen`, `quittieren`, `gruppe_anlegen`, …) from
//! a logged-in device; the deposit decoding and the ordering/storage code behind it.
#![no_main]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use libfuzzer_sys::fuzz_target;
use rusqlite::params;
use server::{Konfig, TestUhr, Zustand, b64, hash, relais};

/// 2027-01-01 12:00 UTC.
const START: u64 = 1_798_804_800;
/// Fixed session token of the fuzz device (base64url of 32 × 0x07).
const TOKEN: [u8; 32] = [7; 32];

struct Umgebung {
    z: Zustand,
    uhr: Arc<TestUhr>,
    sitzung: String,
}

fn umgebung() -> &'static Umgebung {
    static U: OnceLock<Umgebung> = OnceLock::new();
    U.get_or_init(|| {
        let verzeichnis = std::env::temp_dir().join(format!("server-fuzz-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&verzeichnis);
        let konfig = Konfig {
            daten: verzeichnis.join("daten"),
            web: verzeichnis.join("web"),
            ..Konfig::default()
        };
        let uhr = Arc::new(TestUhr::neu(START));
        let z = Zustand::oeffnen(konfig, uhr.clone()).expect("state");
        {
            let db = z.db();
            for (id, name) in [(1, "alice"), (2, "bob")] {
                db.execute(
                    "INSERT INTO konten (id, name, tag) VALUES (?1, ?2, 0)",
                    params![id, name],
                )
                .unwrap();
                db.execute(
                    "INSERT INTO geraete (id, konto, ed25519, mldsa, credential, tag)
                     VALUES (?1, ?1, ?2, x'00', x'00', 0)",
                    params![id, vec![id as u8; 32]],
                )
                .unwrap();
                db.execute(
                    "INSERT INTO anfrage_postfaecher (konto) VALUES (?1)",
                    params![id],
                )
                .unwrap();
            }
            db.execute(
                "INSERT INTO sitzungen (token_hash, geraet, ablauf_tag) VALUES (?1, 1, ?2)",
                params![hash(&TOKEN).to_vec(), i64::MAX],
            )
            .unwrap();
        }
        Umgebung {
            z,
            uhr,
            sitzung: b64(&TOKEN),
        }
    })
}

fuzz_target!(|daten: &[u8]| {
    static N: AtomicU64 = AtomicU64::new(0);
    let u = umgebung();
    // Fresh rate-limit windows now and then, so limits do not hide the code behind them.
    if N.fetch_add(1, Ordering::Relaxed) % 1000 == 999 {
        u.uhr.vorstellen(3600);
    }
    let Ok(text) = std::str::from_utf8(daten) else {
        return;
    };
    let antwort = relais::befehl(&u.z, Some(&u.sitzung), text);
    assert!(antwort.is_object());
});
