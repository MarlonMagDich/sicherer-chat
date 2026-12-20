//! BA-33 (AE-23): ephemeral typing relay `tippt` – token-checked, rate-limited (~1 per 3 s per
//! device and mailbox), handed only to the in-memory broadcast; never stored, never pushed.

use std::sync::Arc;

use rusqlite::params;
use serde_json::{Value, json};
use server::relais::{MAX_TIPPT, befehl};
use server::{Konfig, TestUhr, Zustand, b64, hash, zufall};

const START: u64 = 1_798_804_800;

struct Umgebung {
    z: Zustand,
    uhr: Arc<TestUhr>,
    sitzung: String,
    _verzeichnis: tempfile::TempDir,
}

fn umgebung() -> Umgebung {
    let verzeichnis = tempfile::tempdir().unwrap();
    let konfig = Konfig {
        daten: verzeichnis.path().join("daten"),
        ..Konfig::default()
    };
    let uhr = Arc::new(TestUhr::neu(START));
    let z = Zustand::oeffnen(konfig, uhr.clone()).unwrap();
    let token = zufall::<32>();
    {
        let db = z.db();
        db.execute(
            "INSERT INTO konten (id, name, tag) VALUES (1, 'alice', 0)",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO geraete (id, konto, ed25519, mldsa, credential, tag)
             VALUES (1, 1, ?1, x'00', x'00', 0)",
            params![vec![1u8; 32]],
        )
        .unwrap();
        db.execute(
            "INSERT INTO sitzungen (token_hash, geraet, ablauf_tag) VALUES (?1, 1, ?2)",
            params![hash(&token).to_vec(), i64::MAX],
        )
        .unwrap();
    }
    Umgebung {
        z,
        uhr,
        sitzung: b64(&token),
        _verzeichnis: verzeichnis,
    }
}

impl Umgebung {
    fn rufen(&self, b: Value) -> Value {
        befehl(&self.z, Some(&self.sitzung), &b.to_string())
    }

    fn zeilen(&self, tabelle: &str) -> i64 {
        self.z
            .db()
            .query_row(&format!("SELECT COUNT(*) FROM {tabelle}"), [], |r| r.get(0))
            .unwrap()
    }
}

fn tippt(p: &[u8], t: &[u8], n: usize) -> Value {
    json!({ "typ": "tippt", "ziel": "gruppe", "postfach": b64(p), "token": b64(t),
            "daten": b64(&vec![7u8; n]) })
}

#[tokio::test]
async fn tippt_fluechtig_gedrosselt_nie_gespeichert() {
    let u = umgebung();
    let (p, t) = (zufall::<32>(), zufall::<32>());
    let r = u.rufen(
        json!({ "typ": "gruppe_anlegen", "postfach": b64(&p), "token": b64(&t), "epoche": 0 }),
    );
    assert_eq!(r["ok"], true, "{r}");
    let (nachrichten, wecker) = (u.zeilen("nachrichten"), u.zeilen("push_wecker"));
    let mut empfang = u.z.fluechtig.subscribe();

    // Relayed to the broadcast only.
    assert_eq!(u.rufen(tippt(&p, &t, 600))["ok"], true);
    let f = empfang.try_recv().unwrap();
    assert_eq!(f.postfach.schluessel, p.to_vec());
    assert_eq!(&*f.daten, b64(&[7u8; 600]));

    // ~1 per 3 s per device and mailbox.
    let r = u.rufen(tippt(&p, &t, 600));
    assert_eq!(r["fehler"], "zu_viele_anfragen", "{r}");
    assert!(empfang.try_recv().is_err());
    u.uhr.vorstellen(3);
    assert_eq!(u.rufen(tippt(&p, &t, 600))["ok"], true);
    assert!(empfang.try_recv().is_ok());

    // Wrong token or oversize: refused, nothing relayed.
    u.uhr.vorstellen(3);
    let r = u.rufen(tippt(&p, &zufall::<32>(), 600));
    assert_eq!(r["ok"], Value::Null, "{r}");
    assert!(r["fehler"].is_string());
    let r = u.rufen(tippt(&p, &t, MAX_TIPPT + 1));
    assert_eq!(r["fehler"], "zu_gross", "{r}");
    assert!(empfang.try_recv().is_err());

    // Never stored, never a push wake-up.
    assert_eq!(u.zeilen("nachrichten"), nachrichten);
    assert_eq!(u.zeilen("push_wecker"), wecker);
}
