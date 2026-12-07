//! Attack tests (BA-13 T07, threat model B-12–B-14): oversize deposits and uploads, guessing
//! of delivery tokens, mailbox ids, session tokens, blob refs and contact codes. Accounts and
//! sessions are seeded directly into the database; commands go through `relais::befehl`.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use rusqlite::params;
use serde_json::{Value, json};
use server::relais::{MAX_ANWENDUNG, MAX_STEUERUNG, befehl};
use server::{Konfig, TestUhr, Zustand, b64, hash, zufall};
use tower::ServiceExt;

const START: u64 = 1_798_804_800;

struct Umgebung {
    z: Zustand,
    app: axum::Router,
    /// Session tokens (base64url) of alice (device 1) and bob (device 2).
    alice: String,
    bob: String,
    _verzeichnis: tempfile::TempDir,
}

fn umgebung() -> Umgebung {
    let verzeichnis = tempfile::tempdir().unwrap();
    let konfig = Konfig {
        daten: verzeichnis.path().join("daten"),
        web: verzeichnis.path().join("web"),
        ..Konfig::default()
    };
    let z = Zustand::oeffnen(konfig.clone(), Arc::new(TestUhr::neu(START))).unwrap();
    let mut sitzungen = Vec::new();
    {
        let db = z.db();
        for (id, name) in [(1i64, "alice"), (2, "bob")] {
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
            let token = zufall::<32>();
            db.execute(
                "INSERT INTO sitzungen (token_hash, geraet, ablauf_tag) VALUES (?1, ?2, ?3)",
                params![hash(&token).to_vec(), id, i64::MAX],
            )
            .unwrap();
            sitzungen.push(b64(&token));
        }
    }
    let app = server::app(z.clone(), &konfig.web);
    Umgebung {
        z,
        app,
        bob: sitzungen.pop().unwrap(),
        alice: sitzungen.pop().unwrap(),
        _verzeichnis: verzeichnis,
    }
}

impl Umgebung {
    fn rufen(&self, sitzung: &str, b: Value) -> Value {
        befehl(&self.z, Some(sitzung), &b.to_string())
    }

    /// Group mailbox at epoch 0 created by alice; returns (mailbox id, token).
    fn gruppe(&self) -> ([u8; 32], [u8; 32]) {
        let (p, t) = (zufall::<32>(), zufall::<32>());
        let r = self.rufen(
            &self.alice,
            json!({ "typ": "gruppe_anlegen", "postfach": b64(&p), "token": b64(&t), "epoche": 0 }),
        );
        assert_eq!(r["ok"], true, "{r}");
        (p, t)
    }

    async fn http(
        &self,
        methode: &str,
        pfad: &str,
        sitzung: &str,
        body: Body,
    ) -> (StatusCode, Vec<u8>) {
        let a = Request::builder()
            .method(methode)
            .uri(pfad)
            .header("authorization", format!("Bearer {sitzung}"))
            .header("content-type", "application/json")
            .body(body)
            .unwrap();
        let r = self.app.clone().oneshot(a).await.unwrap();
        let s = r.status();
        (
            s,
            r.into_body().collect().await.unwrap().to_bytes().to_vec(),
        )
    }
}

fn einwurf(p: &[u8], t: &[u8], n: usize, commit: bool) -> Value {
    json!({ "typ": "einwerfen", "ziel": "gruppe", "postfach": b64(p), "token": b64(t),
            "epoche": 0, "commit": commit, "erwartet": 2, "daten": b64(&vec![1u8; n]) })
}

#[tokio::test]
async fn uebergrosse_einlage() {
    let u = umgebung();
    let (p, t) = u.gruppe();
    // Application item one byte above the largest padding bucket.
    assert_eq!(
        u.rufen(&u.alice, einwurf(&p, &t, MAX_ANWENDUNG + 1, false))["fehler"],
        "zu_gross"
    );
    // Commit / control items above 2 MiB.
    assert_eq!(
        u.rufen(&u.alice, einwurf(&p, &t, MAX_STEUERUNG + 1, true))["fehler"],
        "zu_gross"
    );
    let anfrage = json!({ "typ": "einwerfen", "ziel": "anfrage", "name": "bob",
                          "daten": b64(&vec![1u8; MAX_STEUERUNG + 1]) });
    assert_eq!(u.rufen(&u.alice, anfrage)["fehler"], "zu_gross");
    let geraet = json!({ "typ": "einwerfen", "ziel": "geraet", "postfach": b64(&[3u8; 32]),
                         "daten": b64(&vec![1u8; MAX_STEUERUNG + 1]) });
    assert_eq!(u.rufen(&u.alice, geraet)["fehler"], "zu_gross");
    // Nothing was stored.
    let n: i64 =
        u.z.db()
            .query_row("SELECT COUNT(*) FROM nachrichten", [], |r| r.get(0))
            .unwrap();
    assert_eq!(n, 0);
    // Blob upload above 25.5 MiB is cut off while streaming.
    let gross = vec![0u8; server::dateien::MAX_DATEI as usize + 1];
    let (s, _) = u
        .http(
            "POST",
            "/api/dateien?erwartet=1",
            &u.alice,
            Body::from(gross),
        )
        .await;
    assert!(s.is_client_error(), "{s}");
    let dateien = std::fs::read_dir(u.z.konfig.dateien()).unwrap().count();
    assert_eq!(dateien, 0, "no blob left on disk");
}

#[tokio::test]
async fn token_raten() {
    let u = umgebung();
    let (p, t) = u.gruppe();
    assert_eq!(u.rufen(&u.alice, einwurf(&p, &t, 100, false))["ok"], true);
    // Bob knows the mailbox id (e.g. from Cloudflare logs) but not the token.
    let mut fehler = std::collections::HashSet::new();
    for _ in 0..200 {
        let falsch = zufall::<32>();
        let r = u.rufen(&u.bob, einwurf(&p, &falsch, 100, false));
        fehler.insert(r["fehler"].to_string());
        let r = u.rufen(
            &u.bob,
            json!({ "typ": "abholen", "ziel": "gruppe", "postfach": b64(&p), "token": b64(&falsch),
                    "leser": b64(&[2u8; 16]), "ab": 0 }),
        );
        fehler.insert(r["fehler"].to_string());
        let r = u.rufen(
            &u.bob,
            json!({ "typ": "gruppe_loeschen", "postfach": b64(&p), "token": b64(&falsch) }),
        );
        fehler.insert(r["fehler"].to_string());
    }
    // Wrong token and unknown mailbox look the same (no enumeration of mailbox ids).
    let r = u.rufen(&u.bob, einwurf(&zufall::<32>(), &t, 100, false));
    fehler.insert(r["fehler"].to_string());
    assert_eq!(fehler.len(), 1, "uniform error: {fehler:?}");
    assert!(!fehler.contains("null"));
    // The group is intact.
    let r = u.rufen(
        &u.alice,
        json!({ "typ": "abholen", "ziel": "gruppe", "postfach": b64(&p), "token": b64(&t),
                "leser": b64(&[1u8; 16]), "ab": 0 }),
    );
    assert_eq!(r["eintraege"].as_array().map(Vec::len), Some(1), "{r}");

    // Guessed session tokens are not logged in.
    for _ in 0..50 {
        let r = befehl(
            &u.z,
            None,
            &json!({ "typ": "anmelden", "sitzung": b64(&zufall::<32>()) }).to_string(),
        );
        assert_eq!(r["fehler"], "nicht_angemeldet");
    }
    let r = befehl(
        &u.z,
        Some(&b64(&zufall::<32>())),
        &json!({ "typ": "abholen", "ziel": "anfrage" }).to_string(),
    );
    assert_eq!(r["fehler"], "nicht_angemeldet");

    // Guessed blob refs: uniform 404.
    for _ in 0..20 {
        let pfad = format!(
            "/api/dateien/{}?leser={}",
            b64(&zufall::<32>()),
            b64(&[1u8; 16])
        );
        let (s, _) = u.http("GET", &pfad, &u.bob, Body::empty()).await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }

    // Guessed contact codes: rejected, then rate-limited per account.
    let mut status = Vec::new();
    for i in 0..30 {
        let code = format!("ABCD-EFGH-{i:04}");
        let (s, body) = u
            .http(
                "POST",
                "/api/kontaktcodes/einloesen",
                &u.bob,
                Body::from(json!({ "code": code }).to_string()),
            )
            .await;
        assert!(s.is_client_error(), "{s}");
        status.push(String::from_utf8_lossy(&body).to_string());
    }
    assert!(
        status.last().unwrap().contains("zu_viele_anfragen"),
        "{status:?}"
    );
}

/// PA2-02: the directory returns the inbox certificates stored for a name without consuming
/// anything; unknown names are `nicht_gefunden`; one caller's limit never blocks another.
#[tokio::test]
async fn verzeichnis_liefert_ausweise_ohne_verbrauch() {
    let u = umgebung();
    let (s, b) = u
        .http("GET", "/api/verzeichnis/bob", &u.alice, Body::empty())
        .await;
    assert_eq!(s, StatusCode::OK);
    let v: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(v["ausweise"], json!([b64(&[0u8])]));
    let (s, _) = u
        .http("GET", "/api/verzeichnis/niemand", &u.alice, Body::empty())
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let mut abgewiesen = 0;
    for _ in 0..130 {
        let (s, _) = u
            .http("GET", "/api/verzeichnis/bob", &u.alice, Body::empty())
            .await;
        if s == StatusCode::TOO_MANY_REQUESTS {
            abgewiesen += 1;
        }
    }
    assert_eq!(abgewiesen, 130 + 2 - 120);
    let (s, _) = u
        .http("GET", "/api/verzeichnis/bob", &u.bob, Body::empty())
        .await;
    assert_eq!(s, StatusCode::OK);
}
