//! In-process API tests (BA-04 T10).

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt;
use libcrux_ml_dsa::ml_dsa_65 as mldsa;
use serde_json::{Value, json};
use server::{Konfig, TestUhr, Zustand, b64, hash, konto, zufall};
use tower::ServiceExt;

/// 2027-01-01 12:00 UTC.
const START: u64 = 1_798_804_800;

struct Umgebung {
    z: Zustand,
    uhr: Arc<TestUhr>,
    app: Router,
    _verzeichnis: tempfile::TempDir,
}

impl Umgebung {
    fn neu() -> Self {
        Self::mit(|_| {})
    }

    fn mit(anpassen: impl FnOnce(&mut Konfig)) -> Self {
        let verzeichnis = tempfile::tempdir().unwrap();
        let mut konfig = Konfig {
            daten: verzeichnis.path().join("daten"),
            ..Konfig::default()
        };
        anpassen(&mut konfig);
        let uhr = Arc::new(TestUhr::neu(START));
        let z = Zustand::oeffnen(konfig.clone(), uhr.clone()).unwrap();
        let app = server::app(z.clone());
        Self {
            z,
            uhr,
            app,
            _verzeichnis: verzeichnis,
        }
    }

    async fn roh(
        &self,
        methode: Method,
        pfad: &str,
        sitzung: Option<&str>,
        body: Body,
    ) -> (StatusCode, Vec<u8>) {
        let mut a = Request::builder().method(methode).uri(pfad);
        if let Some(s) = sitzung {
            a = a.header("authorization", format!("Bearer {s}"));
        }
        let antwort = self
            .app
            .clone()
            .oneshot(a.body(body).unwrap())
            .await
            .unwrap();
        let status = antwort.status();
        let bytes = antwort.into_body().collect().await.unwrap().to_bytes();
        (status, bytes.to_vec())
    }

    async fn json(
        &self,
        methode: Method,
        pfad: &str,
        sitzung: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let body = match body {
            Some(b) => Body::from(b.to_string()),
            None => Body::empty(),
        };
        let mut a = Request::builder().method(methode).uri(pfad);
        if let Some(s) = sitzung {
            a = a.header("authorization", format!("Bearer {s}"));
        }
        let antwort = self
            .app
            .clone()
            .oneshot(
                a.header("content-type", "application/json")
                    .body(body)
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = antwort.status();
        let bytes = antwort.into_body().collect().await.unwrap().to_bytes();
        let wert = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, wert)
    }

    async fn herausforderung(&self) -> [u8; 32] {
        let (s, v) = self
            .json(Method::POST, "/api/herausforderung", None, None)
            .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        server::aus_b64_fest(v["herausforderung"].as_str().unwrap()).unwrap()
    }

    fn einladung(&self) -> String {
        server::einladungen::einladung_anlegen(&self.z.db(), None, self.z.jetzt()).unwrap()
    }

    /// Registers `name` with a fresh device; returns (status, body, device).
    async fn registrieren(
        &self,
        name: &str,
        einladung: Option<&str>,
    ) -> (StatusCode, Value, Geraet) {
        self.registrieren_mit(name, einladung, |_| Value::Null)
            .await
    }

    /// [`Self::registrieren`] with an attestation built from the signed message (BA-21).
    async fn registrieren_mit(
        &self,
        name: &str,
        einladung: Option<&str>,
        attest: impl Fn(&[u8]) -> Value,
    ) -> (StatusCode, Value, Geraet) {
        let g = Geraet::neu();
        let h = self.herausforderung().await;
        let credential = format!("credential:{name}").into_bytes();
        let n = konto::registrierungs_nachricht(&h, &g.postfach(), &credential, name);
        let (s, v) = self
            .json(
                Method::POST,
                "/api/konto",
                None,
                Some(json!({
                    "name": name,
                    "einladung": einladung,
                    "herausforderung": b64(&h),
                    "geraet": {
                        "ed25519": b64(&g.ed_pk),
                        "mldsa": b64(g.ml.verification_key.as_slice()),
                        "credential": b64(&credential),
                        "postfach": b64(&g.postfach()),
                        "signatur_ed25519": b64(&g.ed(&n)),
                        "signatur_mldsa": b64(&g.mldsa(&n)),
                    },
                    "attestierung": attest(&n),
                })),
            )
            .await;
        (s, v, g)
    }

    /// Registers with a fresh operator invite and returns the session token.
    async fn konto(&self, name: &str) -> (String, Geraet) {
        let e = self.einladung();
        let (s, v, g) = self.registrieren(name, Some(&e)).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        (v["sitzung"].as_str().unwrap().to_string(), g)
    }
}

struct Geraet {
    ed_sk: [u8; 32],
    ed_pk: [u8; 32],
    ml: mldsa::MLDSA65KeyPair,
    ml_saat: [u8; 32],
    postfach_token: [u8; 32],
}

impl Geraet {
    fn neu() -> Self {
        Self::mit_konto(zufall::<32>())
    }

    /// A further device of the same account (same ML-DSA-65 account key, BA-09).
    fn weiteres(&self) -> Self {
        Self::mit_konto(self.ml_saat)
    }

    fn mit_konto(ml_saat: [u8; 32]) -> Self {
        let ed_sk = zufall::<32>();
        let mut ed_pk = [0u8; 32];
        libcrux_ed25519::secret_to_public(&mut ed_pk, &ed_sk);
        Self {
            ed_sk,
            ed_pk,
            ml: mldsa::generate_key_pair(ml_saat),
            ml_saat,
            postfach_token: zufall::<32>(),
        }
    }

    fn postfach(&self) -> [u8; 32] {
        hash(&self.postfach_token)
    }

    fn ed(&self, n: &[u8]) -> [u8; 64] {
        libcrux_ed25519::sign(n, &self.ed_sk).unwrap()
    }

    fn mldsa(&self, n: &[u8]) -> Vec<u8> {
        mldsa::sign(
            &self.ml.signing_key,
            n,
            konto::MLDSA_KONTEXT,
            zufall::<32>(),
        )
        .unwrap()
        .as_slice()
        .to_vec()
    }
}

async fn anmelden(u: &Umgebung, g: &Geraet) -> (StatusCode, Value) {
    let h = u.herausforderung().await;
    let n = konto::anmelde_nachricht(&h);
    u.json(
        Method::POST,
        "/api/anmeldung",
        None,
        Some(json!({
            "ed25519": b64(&g.ed_pk),
            "herausforderung": b64(&h),
            "signatur_ed25519": b64(&g.ed(&n)),
            "signatur_mldsa": b64(&g.mldsa(&n)),
        })),
    )
    .await
}

// ---------------------------------------------------------------- registration and login

#[tokio::test]
async fn registrierung_nur_mit_einladung() {
    let u = Umgebung::neu();
    let (s, v, _) = u.registrieren("alice", None).await;
    assert_eq!(
        (s, v["fehler"].as_str()),
        (StatusCode::FORBIDDEN, Some("einladung_ungueltig"))
    );
    let (s, v, _) = u
        .registrieren("alice", Some("aaaa-bbbb-cccc-dddd-eeee-ffff"))
        .await;
    assert_eq!(v["fehler"], "einladung_ungueltig", "{s}");

    let e = u.einladung();
    let (s, v, _) = u.registrieren("alice", Some(&e)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["name"], "alice");
    // One-time: the same invite does not work twice.
    let (_, v, _) = u.registrieren("bob", Some(&e)).await;
    assert_eq!(v["fehler"], "einladung_ungueltig");
}

#[tokio::test]
async fn name_vergeben_verbraucht_einladung_nicht() {
    let u = Umgebung::neu();
    u.konto("alice").await;
    let e = u.einladung();
    let (s, v, _) = u.registrieren("alice", Some(&e)).await;
    assert_eq!(
        (s, v["fehler"].as_str()),
        (StatusCode::CONFLICT, Some("name_vergeben"))
    );
    let (s, _, _) = u.registrieren("bob", Some(&e)).await;
    assert_eq!(s, StatusCode::CREATED);
    // Name rule.
    let (s, v, _) = u.registrieren("Ungueltig!", Some(&u.einladung())).await;
    assert_eq!(
        (s, v["fehler"].as_str()),
        (StatusCode::BAD_REQUEST, Some("ungueltig"))
    );
}

#[tokio::test]
async fn einladung_laeuft_ab() {
    let u = Umgebung::neu();
    let e = u.einladung();
    u.uhr.vorstellen(7 * 86_400 + 3600);
    let (_, v, _) = u.registrieren("alice", Some(&e)).await;
    assert_eq!(v["fehler"], "einladung_ungueltig");
}

#[tokio::test]
async fn schalter_offen_per_umgebung_und_cli() {
    let u = Umgebung::mit(|k| k.registrierung = server::Registrierung::Offen);
    let (s, _, _) = u.registrieren("alice", None).await;
    assert_eq!(s, StatusCode::CREATED);

    let u = Umgebung::neu();
    server::db::einstellung_setzen(&u.z.db(), "registrierung", "offen").unwrap();
    let (s, _, _) = u.registrieren("alice", None).await;
    assert_eq!(s, StatusCode::CREATED);
    server::db::einstellung_setzen(&u.z.db(), "registrierung", "einladung").unwrap();
    let (_, v, _) = u.registrieren("bob", None).await;
    assert_eq!(v["fehler"], "einladung_ungueltig");
}

#[tokio::test]
async fn registrierung_braucht_beide_signaturen() {
    let u = Umgebung::neu();
    let g = Geraet::neu();
    let h = u.herausforderung().await;
    let n = konto::registrierungs_nachricht(&h, &g.postfach(), b"c", "alice");
    let fremd = Geraet::neu();
    let (s, v) = u
        .json(
            Method::POST,
            "/api/konto",
            None,
            Some(json!({
                "name": "alice", "einladung": u.einladung(), "herausforderung": b64(&h),
                "geraet": {
                    "ed25519": b64(&g.ed_pk), "mldsa": b64(g.ml.verification_key.as_slice()),
                    "credential": b64(b"c"), "postfach": b64(&g.postfach()),
                    "signatur_ed25519": b64(&g.ed(&n)), "signatur_mldsa": b64(&fremd.mldsa(&n)),
                }
            })),
        )
        .await;
    assert_eq!(
        (s, v["fehler"].as_str()),
        (StatusCode::FORBIDDEN, Some("signatur_ungueltig"))
    );
}

#[tokio::test]
async fn anmeldung_und_sitzung() {
    let u = Umgebung::neu();
    let (_, g) = u.konto("alice").await;
    let (s, v) = anmelden(&u, &g).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let sitzung = v["sitzung"].as_str().unwrap().to_string();
    assert_eq!(v["name"], "alice");

    // Unknown device and replayed challenge get the same answer.
    let (s, v) = anmelden(&u, &Geraet::neu()).await;
    assert_eq!(
        (s, v["fehler"].as_str()),
        (StatusCode::FORBIDDEN, Some("anmeldung_fehlgeschlagen"))
    );

    let (s, _) = u
        .json(Method::POST, "/api/abmeldung", Some(&sitzung), None)
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, v) = u
        .json(Method::POST, "/api/abmeldung", Some(&sitzung), None)
        .await;
    assert_eq!(
        (s, v["fehler"].as_str()),
        (StatusCode::UNAUTHORIZED, Some("nicht_angemeldet"))
    );
}

#[tokio::test]
async fn sitzung_laeuft_ab() {
    let u = Umgebung::neu();
    let (sitzung, _) = u.konto("alice").await;
    u.uhr.vorstellen((konto::SITZUNG_TAGE as u64 + 1) * 86_400);
    let (s, _) = u
        .json(Method::POST, "/api/abmeldung", Some(&sitzung), None)
        .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

// ---------------------------------------------------------------- key directory

async fn pakete_hochladen(u: &Umgebung, sitzung: &str, anzahl: usize, reserve: bool) -> Value {
    let pakete: Vec<String> = (0..anzahl)
        .map(|i| b64(format!("paket-{i}").as_bytes()))
        .collect();
    let mut body = json!({ "pakete": pakete });
    if reserve {
        body["reserve"] = json!(b64(b"reserve"));
    }
    let (s, v) = u
        .json(
            Method::POST,
            "/api/schluesselpakete",
            Some(sitzung),
            Some(body),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v
}

#[tokio::test]
async fn schluesselpakete_werden_verbraucht_reserve_nie() {
    let u = Umgebung::neu();
    let (alice, _) = u.konto("alice").await;
    let (bob, _) = u.konto("bob").await;
    let v = pakete_hochladen(&u, &bob, 2, true).await;
    assert_eq!(v["schluesselpakete"], 2);
    assert_eq!(v["wenige_schluesselpakete"], true);

    let mut erhalten = Vec::new();
    for _ in 0..4 {
        let (s, v) = u
            .json(Method::GET, "/api/schluesselpakete/bob", Some(&alice), None)
            .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        let g = &v["geraete"].as_array().unwrap()[0];
        assert!(g["credential"].is_string() && g["postfach"].is_string());
        erhalten.push(g["schluesselpaket"].as_str().unwrap().to_string());
    }
    assert_eq!(
        erhalten,
        [
            b64(b"paket-0"),
            b64(b"paket-1"),
            b64(b"reserve"),
            b64(b"reserve")
        ]
    );
    let (_, v) = u
        .json(Method::GET, "/api/schluesselpakete", Some(&bob), None)
        .await;
    assert_eq!(
        (v["schluesselpakete"].as_i64(), v["reserve"].as_bool()),
        (Some(0), Some(true))
    );

    let v = pakete_hochladen(&u, &bob, 20, true).await;
    assert_eq!(v["wenige_schluesselpakete"], false);
}

#[tokio::test]
async fn keine_aufzaehlung_im_verzeichnis() {
    let u = Umgebung::neu();
    let (alice, _) = u.konto("alice").await;
    let (_bob, _) = u.konto("bob").await; // registered, but without key packages
    let mut antworten = Vec::new();
    for pfad in ["bob", "niemand", "Ungueltig!", "bo"] {
        let (s, v) = u
            .json(
                Method::GET,
                &format!("/api/schluesselpakete/{pfad}"),
                Some(&alice),
                None,
            )
            .await;
        antworten.push((s, v));
    }
    for (s, v) in &antworten {
        assert_eq!(
            (*s, v),
            (
                StatusCode::NOT_FOUND,
                &json!({ "fehler": "nicht_gefunden" })
            )
        );
    }
    // The own name without further devices: an empty list (contact setup), not an error.
    let (s, v) = u
        .json(
            Method::GET,
            "/api/schluesselpakete/alice",
            Some(&alice),
            None,
        )
        .await;
    assert_eq!((s, v), (StatusCode::OK, json!({ "geraete": [] })));
    // No listing endpoint, and no lookup without a session.
    let (s, _) = u
        .json(Method::GET, "/api/schluesselpakete/", Some(&alice), None)
        .await;
    assert_ne!(s, StatusCode::OK);
    let (s, _) = u
        .json(Method::GET, "/api/schluesselpakete/bob", None, None)
        .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn verzeichnis_ratenbegrenzung_pro_sitzung() {
    let u = Umgebung::neu();
    let (alice, _) = u.konto("alice").await;
    let (carol, _) = u.konto("carol").await;
    let (max, _) = server::begrenzung::grenze::SCHLUESSELPAKETE;
    // Distinct names: one name alone has a lower limit over all callers (PB-02).
    for i in 0..max {
        let (s, _) = u
            .json(
                Method::GET,
                &format!("/api/schluesselpakete/niemand{i}"),
                Some(&alice),
                None,
            )
            .await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }
    let (s, v) = u
        .json(
            Method::GET,
            "/api/schluesselpakete/niemand",
            Some(&alice),
            None,
        )
        .await;
    assert_eq!(
        (s, v["fehler"].as_str()),
        (StatusCode::TOO_MANY_REQUESTS, Some("zu_viele_anfragen"))
    );
    // Another session is unaffected; after the window the limit resets.
    let (s, _) = u
        .json(
            Method::GET,
            "/api/schluesselpakete/niemand",
            Some(&carol),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    u.uhr.vorstellen(3600);
    let (s, _) = u
        .json(
            Method::GET,
            "/api/schluesselpakete/niemand",
            Some(&alice),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

// ---------------------------------------------------------------- invites and contact codes

#[tokio::test]
async fn einladungen_pro_konto_begrenzt() {
    let u = Umgebung::mit(|k| k.einladungen_pro_konto = 2);
    let (alice, alice_geraet) = u.konto("alice").await;
    let mut codes = Vec::new();
    for i in 1..=2 {
        let (s, v) = u
            .json(Method::POST, "/api/einladungen", Some(&alice), None)
            .await;
        assert_eq!(
            (s, v["offen"].as_i64()),
            (StatusCode::CREATED, Some(i)),
            "{v}"
        );
        codes.push(v["code"].as_str().unwrap().to_string());
    }
    let (s, v) = u
        .json(Method::POST, "/api/einladungen", Some(&alice), None)
        .await;
    assert_eq!(
        (s, v["fehler"].as_str()),
        (StatusCode::CONFLICT, Some("einladungen_aufgebraucht"))
    );
    // A used invite frees a slot.
    let (s, _, _) = u.registrieren("bob", Some(&codes[0])).await;
    assert_eq!(s, StatusCode::CREATED);
    let (_, v) = u
        .json(Method::GET, "/api/einladungen", Some(&alice), None)
        .await;
    assert_eq!(
        (v["offen"].as_i64(), v["max"].as_i64()),
        (Some(1), Some(2)),
        "{v}"
    );
    assert_eq!(v["einladungen"].as_array().map(Vec::len), Some(1), "{v}");

    // PB2-03: consumed invites still count, at most 2 × max per 30 days (here 4).
    for name in ["carol", "dave"] {
        let (s, v) = u
            .json(Method::POST, "/api/einladungen", Some(&alice), None)
            .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        let (s, _, _) = u.registrieren(name, v["code"].as_str()).await;
        assert_eq!(s, StatusCode::CREATED);
    }
    let (s, v) = u
        .json(Method::POST, "/api/einladungen", Some(&alice), None)
        .await;
    assert_eq!(
        (s, v["fehler"].as_str()),
        (StatusCode::CONFLICT, Some("einladungen_monat"))
    );
    u.uhr.vorstellen(31 * 86_400);
    let (_, v) = anmelden(&u, &alice_geraet).await;
    let alice = v["sitzung"].as_str().unwrap().to_string();
    let (s, v) = u
        .json(Method::POST, "/api/einladungen", Some(&alice), None)
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
}

#[tokio::test]
async fn einladung_zurueckziehen_nur_eigene_unbenutzte() {
    let u = Umgebung::neu();
    let (alice, _) = u.konto("alice").await;
    let (mallory, _) = u.konto("mallory").await;
    let mut einladungen = Vec::new();
    for _ in 0..3 {
        let (s, v) = u
            .json(Method::POST, "/api/einladungen", Some(&alice), None)
            .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        let code = v["code"].as_str().unwrap().to_string();
        let id = v["id"].as_str().unwrap().to_string();
        assert_eq!(id.len(), 43);
        einladungen.push((code, id));
    }
    // List: own open invites with id and expiry, nobody else's.
    let (_, v) = u
        .json(Method::GET, "/api/einladungen", Some(&alice), None)
        .await;
    let ids: Vec<&str> = v["einladungen"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 3, "{v}");
    for (_, id) in &einladungen {
        assert!(ids.contains(&id.as_str()));
    }
    assert!(v["einladungen"][0]["ablauf_tag"].as_i64().is_some());
    let (_, v) = u
        .json(Method::GET, "/api/einladungen", Some(&mallory), None)
        .await;
    assert_eq!(v["einladungen"], json!([]), "{v}");

    // Another account can neither revoke by code nor by id (same 404 as unknown).
    let (code0, id0) = &einladungen[0];
    for weg in [code0, id0] {
        let (s, v) = u
            .json(
                Method::DELETE,
                &format!("/api/einladungen/{weg}"),
                Some(&mallory),
                None,
            )
            .await;
        assert_eq!(
            (s, v["fehler"].as_str()),
            (StatusCode::NOT_FOUND, Some("nicht_gefunden")),
            "{v}"
        );
    }
    // Without a session: rejected.
    let (s, _) = u
        .json(
            Method::DELETE,
            &format!("/api/einladungen/{id0}"),
            None,
            None,
        )
        .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    // The creator revokes by code; the invite cannot be redeemed any more, revoking again is 404.
    let (s, _) = u
        .json(
            Method::DELETE,
            &format!("/api/einladungen/{code0}"),
            Some(&alice),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, v, _) = u.registrieren("bob", Some(code0)).await;
    assert_eq!(
        (s, v["fehler"].as_str()),
        (StatusCode::FORBIDDEN, Some("einladung_ungueltig")),
        "{v}"
    );
    let (s, _) = u
        .json(
            Method::DELETE,
            &format!("/api/einladungen/{code0}"),
            Some(&alice),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // … and by id from the list.
    let (code1, id1) = &einladungen[1];
    let (s, _) = u
        .json(
            Method::DELETE,
            &format!("/api/einladungen/{id1}"),
            Some(&alice),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _, _) = u.registrieren("bob", Some(code1)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // A used invite cannot be revoked (already consumed).
    let (code2, id2) = &einladungen[2];
    let (s, _, _) = u.registrieren("carol", Some(code2)).await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, _) = u
        .json(
            Method::DELETE,
            &format!("/api/einladungen/{id2}"),
            Some(&alice),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, v) = u
        .json(Method::GET, "/api/einladungen", Some(&alice), None)
        .await;
    assert_eq!(
        (v["offen"].as_i64(), v["einladungen"].clone()),
        (Some(0), json!([])),
        "{v}"
    );

    // Garbage path segments are a plain 404.
    let (s, _) = u
        .json(
            Method::DELETE,
            "/api/einladungen/kein-code",
            Some(&alice),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn kontaktcode_24_stunden_einmalig() {
    let u = Umgebung::neu();
    let (alice, _) = u.konto("alice").await;
    let (bob, _) = u.konto("bob").await;
    let neu = || async {
        let (s, v) = u
            .json(Method::POST, "/api/kontaktcodes", Some(&alice), None)
            .await;
        assert_eq!(s, StatusCode::CREATED);
        v["code"].as_str().unwrap().to_string()
    };
    let einloesen = |code: String| {
        let u = &u;
        let bob = bob.clone();
        async move {
            u.json(
                Method::POST,
                "/api/kontaktcodes/einloesen",
                Some(&bob),
                Some(json!({ "code": code })),
            )
            .await
        }
    };
    let code = neu().await;
    let (s, v) = einloesen(code.clone()).await;
    assert_eq!((s, v), (StatusCode::OK, json!({ "name": "alice" })));
    let (s, v) = einloesen(code).await;
    assert_eq!(
        (s, v["fehler"].as_str()),
        (StatusCode::FORBIDDEN, Some("code_ungueltig"))
    );

    let code = neu().await;
    u.uhr.vorstellen(23 * 3600);
    let spaeter = neu().await;
    u.uhr.vorstellen(3600);
    let (_, v) = einloesen(code).await;
    assert_eq!(v["fehler"], "code_ungueltig", "expired after 24 h");
    let (s, _) = einloesen(spaeter).await;
    assert_eq!(s, StatusCode::OK);
}

// ---------------------------------------------------------------- relay (WebSocket)

use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;

type Strom =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

impl Umgebung {
    /// Serves the app on a real socket (needed for WebSocket).
    async fn starten(&self) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let adresse = listener.local_addr().unwrap();
        let app = self
            .app
            .clone()
            .into_make_service_with_connect_info::<std::net::SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        adresse
    }
}

struct Ws {
    strom: Strom,
    id: u64,
    hinweise: Vec<Value>,
}

impl Ws {
    async fn neu(adresse: std::net::SocketAddr, sitzung: &str) -> Self {
        let (strom, _) = tokio_tungstenite::connect_async(format!("ws://{adresse}/api/ws"))
            .await
            .unwrap();
        let mut ws = Self {
            strom,
            id: 0,
            hinweise: Vec::new(),
        };
        let a = ws
            .rufen(json!({ "typ": "anmelden", "sitzung": sitzung }))
            .await;
        assert_eq!(a["ok"], true, "{a}");
        ws
    }

    async fn rufen(&mut self, mut befehl: Value) -> Value {
        self.id += 1;
        befehl["id"] = json!(self.id);
        self.strom
            .send(Message::text(befehl.to_string()))
            .await
            .unwrap();
        loop {
            let v = self.lesen().await;
            if v["id"] == json!(self.id) {
                return v;
            }
            self.hinweise.push(v);
        }
    }

    async fn lesen(&mut self) -> Value {
        let m = tokio::time::timeout(std::time::Duration::from_secs(5), self.strom.next())
            .await
            .expect("reply within 5 s")
            .unwrap()
            .unwrap();
        serde_json::from_str(m.to_text().unwrap()).unwrap()
    }

    async fn hinweis(&mut self) -> Value {
        if !self.hinweise.is_empty() {
            return self.hinweise.remove(0);
        }
        self.lesen().await
    }
}

fn gruppe(epoche: i64) -> ([u8; 32], [u8; 32], Value) {
    let p = zufall::<32>();
    let t = zufall::<32>();
    let b =
        json!({ "typ": "gruppe_anlegen", "postfach": b64(&p), "token": b64(&t), "epoche": epoche });
    (p, t, b)
}

fn anzahl_nachrichten(u: &Umgebung) -> i64 {
    u.z.db()
        .query_row("SELECT COUNT(*) FROM nachrichten", [], |r| r.get(0))
        .unwrap()
}

#[tokio::test]
async fn ws_ohne_anmeldung_abgewiesen() {
    let u = Umgebung::neu();
    let adresse = u.starten().await;
    let (strom, _) = tokio_tungstenite::connect_async(format!("ws://{adresse}/api/ws"))
        .await
        .unwrap();
    let mut ws = Ws {
        strom,
        id: 0,
        hinweise: Vec::new(),
    };
    let (_, _, b) = gruppe(1);
    assert_eq!(ws.rufen(b).await["fehler"], "nicht_angemeldet");
    let a = ws
        .rufen(json!({ "typ": "anmelden", "sitzung": b64(&[0u8; 32]) }))
        .await;
    assert_eq!(a["fehler"], "nicht_angemeldet");
}

#[tokio::test]
async fn gruppe_mehrere_geraete_loeschen_nach_allen_quittungen() {
    let u = Umgebung::neu();
    let adresse = u.starten().await;
    let (alice, _) = u.konto("alice").await;
    let (bob, _) = u.konto("bob").await;
    let mut a = Ws::neu(adresse, &alice).await;
    let mut b = Ws::neu(adresse, &bob).await;
    let (p, t, anlegen) = gruppe(1);
    assert_eq!(a.rufen(anlegen.clone()).await["ok"], true);
    assert_eq!(a.rufen(anlegen).await["fehler"], "postfach_existiert");

    let leser: Vec<String> = (0..3).map(|_| b64(&zufall::<16>())).collect();
    let abholen = |l: &str| json!({ "typ": "abholen", "ziel": "gruppe", "postfach": b64(&p), "token": b64(&t), "leser": l });
    // Bob subscribes (empty mailbox), then Alice deposits two items for 3 expected devices.
    let leer = b.rufen(abholen(&leser[0])).await;
    assert_eq!(
        (
            leer["eintraege"].as_array().unwrap().len(),
            leer["epoche"].as_i64()
        ),
        (0, Some(1))
    );
    for i in 1..=2 {
        let r = a
            .rufen(json!({ "typ": "einwerfen", "ziel": "gruppe", "postfach": b64(&p), "token": b64(&t),
                           "epoche": 1, "commit": false, "erwartet": 3, "daten": b64(format!("m{i}").as_bytes()) }))
            .await;
        assert_eq!(
            (r["ok"].as_bool(), r["seq"].as_i64()),
            (Some(true), Some(i)),
            "{r}"
        );
    }
    let h = b.hinweis().await;
    assert_eq!(
        h,
        json!({ "typ": "neu", "ziel": "gruppe", "postfach": b64(&p) })
    );

    for l in &leser {
        let r = b.rufen(abholen(l)).await;
        let e = r["eintraege"].as_array().unwrap();
        assert_eq!(e.len(), 2, "{r}");
        assert_eq!(
            (
                e[0]["seq"].as_i64(),
                e[0]["epoche"].as_i64(),
                e[0]["commit"].as_bool()
            ),
            (Some(1), Some(1), Some(false))
        );
        assert_eq!(e[1]["daten"], b64(b"m2"));
    }
    let quittieren = |l: &str, bis: i64| json!({ "typ": "quittieren", "ziel": "gruppe", "postfach": b64(&p), "token": b64(&t), "leser": l, "bis": bis });
    // Two of three devices acknowledged: still there; the same device twice does not count twice.
    assert_eq!(b.rufen(quittieren(&leser[0], 2)).await["geloescht"], 0);
    assert_eq!(b.rufen(quittieren(&leser[0], 2)).await["geloescht"], 0);
    assert_eq!(b.rufen(quittieren(&leser[1], 1)).await["geloescht"], 0);
    // Cursor: reader 1 only sees seq 2 now.
    let r = b.rufen(abholen(&leser[1])).await;
    assert_eq!(r["eintraege"].as_array().unwrap().len(), 1);
    assert_eq!(r["zugestellt_bis"], 0);
    assert_eq!(b.rufen(quittieren(&leser[2], 99)).await["geloescht"], 1);
    assert_eq!(anzahl_nachrichten(&u), 1);
    // Deleted after all acks: subscribers are told, `zugestellt_bis` moves (sender's „zugestellt“).
    assert_eq!(
        b.hinweis().await,
        json!({ "typ": "neu", "ziel": "gruppe", "postfach": b64(&p) })
    );
    assert_eq!(b.rufen(abholen(&leser[1])).await["zugestellt_bis"], 1);
    assert_eq!(b.rufen(quittieren(&leser[1], 2)).await["geloescht"], 1);
    assert_eq!(anzahl_nachrichten(&u), 0);
    assert_eq!(b.rufen(abholen(&leser[1])).await["zugestellt_bis"], 2);

    // Wrong token: same answer as unknown mailbox.
    let r = b.rufen(json!({ "typ": "abholen", "ziel": "gruppe", "postfach": b64(&p), "token": b64(&[1u8; 32]) })).await;
    assert_eq!(r["fehler"], "nicht_gefunden");
}

#[tokio::test]
async fn geraet_postfach_und_kontaktanfrage() {
    let u = Umgebung::neu();
    let adresse = u.starten().await;
    let (alice, _) = u.konto("alice").await;
    let (bob, bob_g) = u.konto("bob").await;
    // Second device of bob (device linking is BA-09; inserted directly here).
    let zweit = Geraet::neu();
    {
        let c = u.z.db();
        c.execute(
            "INSERT INTO geraete (konto, ed25519, mldsa, credential, tag)
             SELECT konto, ?1, ?2, x'00', 0 FROM geraete LIMIT 1 OFFSET 1",
            rusqlite::params![zweit.ed_pk, zweit.ml.verification_key.as_slice()],
        )
        .unwrap();
        c.execute(
            "INSERT INTO geraete_postfaecher (token_hash, geraet) VALUES (?1, last_insert_rowid())",
            [zweit.postfach()],
        )
        .unwrap();
    }
    let (s, v) = anmelden(&u, &zweit).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let bob2 = v["sitzung"].as_str().unwrap().to_string();

    let mut a = Ws::neu(adresse, &alice).await;
    let mut b1 = Ws::neu(adresse, &bob).await;
    let mut b2 = Ws::neu(adresse, &bob2).await;

    // Device inbox: Welcome to bob's first device by its public address.
    let r = a
        .rufen(json!({ "typ": "einwerfen", "ziel": "geraet", "postfach": b64(&bob_g.postfach()), "daten": b64(b"welcome") }))
        .await;
    assert_eq!(r["seq"], 1, "{r}");
    let geraet_abholen =
        json!({ "typ": "abholen", "ziel": "geraet", "token": b64(&bob_g.postfach_token) });
    // Only the owning device may fetch, even with the token.
    assert_eq!(
        b2.rufen(geraet_abholen.clone()).await["fehler"],
        "nicht_gefunden"
    );
    let r = b1.rufen(geraet_abholen.clone()).await;
    assert_eq!(
        r["eintraege"],
        json!([{ "seq": 1, "daten": b64(b"welcome") }])
    );
    let r = b1
        .rufen(json!({ "typ": "quittieren", "ziel": "geraet", "token": b64(&bob_g.postfach_token), "bis": 1 }))
        .await;
    assert_eq!(r["geloescht"], 1);

    // Contact request to bob: both devices must fetch it.
    b2.rufen(json!({ "typ": "abholen", "ziel": "anfrage" }))
        .await;
    let r = a
        .rufen(
            json!({ "typ": "einwerfen", "ziel": "anfrage", "name": "bob", "daten": b64(b"hallo") }),
        )
        .await;
    assert_eq!(r["seq"], 1);
    assert_eq!(
        b2.hinweis().await,
        json!({ "typ": "neu", "ziel": "anfrage" })
    );
    let r = a
        .rufen(
            json!({ "typ": "einwerfen", "ziel": "anfrage", "name": "niemand", "daten": b64(b"x") }),
        )
        .await;
    assert_eq!(r["fehler"], "nicht_gefunden");
    for ws in [&mut b1, &mut b2] {
        let r = ws
            .rufen(json!({ "typ": "abholen", "ziel": "anfrage" }))
            .await;
        assert_eq!(r["eintraege"][0]["daten"], b64(b"hallo"));
    }
    let q = json!({ "typ": "quittieren", "ziel": "anfrage", "bis": 1 });
    assert_eq!(b1.rufen(q.clone()).await["geloescht"], 0);
    assert_eq!(b2.rufen(q).await["geloescht"], 1);
    assert_eq!(anzahl_nachrichten(&u), 0);
}

#[tokio::test]
async fn konkurrierende_commits_genau_einer_gewinnt() {
    let u = Umgebung::neu();
    let adresse = u.starten().await;
    let (alice, _) = u.konto("alice").await;
    let (p, t, anlegen) = gruppe(5);
    assert_eq!(
        Ws::neu(adresse, &alice).await.rufen(anlegen).await["ok"],
        true
    );
    let mut verbindungen = Vec::new();
    for _ in 0..12 {
        verbindungen.push(Ws::neu(adresse, &alice).await);
    }
    let ergebnisse = futures_util::future::join_all(verbindungen.iter_mut().enumerate().map(
        |(i, ws)| {
            ws.rufen(json!({ "typ": "einwerfen", "ziel": "gruppe", "postfach": b64(&p), "token": b64(&t),
                             "epoche": 5, "commit": true, "erwartet": 2, "neuer_token": b64(&[i as u8 + 1; 32]),
                             "daten": b64(format!("commit-{i}").as_bytes()) }))
        },
    ))
    .await;
    let gewonnen: Vec<&Value> = ergebnisse.iter().filter(|r| r["ok"] == true).collect();
    assert_eq!(gewonnen.len(), 1, "{ergebnisse:?}");
    assert_eq!(
        (gewonnen[0]["seq"].as_i64(), gewonnen[0]["epoche"].as_i64()),
        (Some(1), Some(6))
    );
    for r in ergebnisse.iter().filter(|r| r["ok"] != true) {
        assert_eq!(r["fehler"], "epoche_veraltet");
        assert_eq!(r["epoche"], 6);
    }
    let ws = &mut verbindungen[0];
    let r = ws
        .rufen(json!({ "typ": "abholen", "ziel": "gruppe", "postfach": b64(&p), "token": b64(&t) }))
        .await;
    assert_eq!(r["eintraege"].as_array().unwrap().len(), 1);
    assert_eq!(r["eintraege"][0]["commit"], true);
    // Next epoch: a commit for 6 is accepted once – with the winner's new token; the replaced
    // token is limited to epochs up to 5 (BA-08 token window).
    let sieger = ergebnisse.iter().position(|r| r["ok"] == true).unwrap();
    let t6 = [sieger as u8 + 1; 32];
    let alt = json!({ "typ": "einwerfen", "ziel": "gruppe", "postfach": b64(&p), "token": b64(&t),
                      "epoche": 6, "commit": true, "erwartet": 2, "daten": b64(b"alt") });
    assert_eq!(ws.rufen(alt).await["fehler"], "epoche_veraltet");
    let commit6 = json!({ "typ": "einwerfen", "ziel": "gruppe", "postfach": b64(&p), "token": b64(&t6),
                          "epoche": 6, "commit": true, "erwartet": 2, "daten": b64(b"c6") });
    assert_eq!(ws.rufen(commit6.clone()).await["epoche"], 7);
    assert_eq!(ws.rufen(commit6).await["fehler"], "epoche_veraltet");
}

#[tokio::test]
async fn eintrag_groesse_begrenzt() {
    let u = Umgebung::neu();
    let adresse = u.starten().await;
    let (alice, _) = u.konto("alice").await;
    let mut ws = Ws::neu(adresse, &alice).await;
    let (p, t, anlegen) = gruppe(0);
    ws.rufen(anlegen).await;
    let einwurf = |n: usize, commit: bool| {
        json!({ "typ": "einwerfen", "ziel": "gruppe", "postfach": b64(&p), "token": b64(&t),
                                     "epoche": 0, "commit": commit, "erwartet": 1, "daten": b64(&vec![0u8; n]) })
    };
    let r = ws
        .rufen(einwurf(server::relais::MAX_ANWENDUNG, false))
        .await;
    assert_eq!(r["ok"], true);
    let r = ws
        .rufen(einwurf(server::relais::MAX_ANWENDUNG + 1, false))
        .await;
    assert_eq!(r["fehler"], "zu_gross");
    let r = ws
        .rufen(einwurf(server::relais::MAX_ANWENDUNG + 1, true))
        .await;
    assert_eq!(r["ok"], true, "commits may be larger");
}

// ---------------------------------------------------------------- blobs

fn dateien_auf_platte(u: &Umgebung) -> usize {
    std::fs::read_dir(u.z.konfig.dateien()).unwrap().count()
}

#[tokio::test]
async fn datei_lebenszyklus() {
    let u = Umgebung::neu();
    let (alice, _) = u.konto("alice").await;
    let (bob, _) = u.konto("bob").await;
    let inhalt: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    let (s, body) = u
        .roh(
            Method::POST,
            "/api/dateien?erwartet=2",
            Some(&alice),
            Body::from(inhalt.clone()),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    let datei = v["datei"].as_str().unwrap().to_string();
    assert_eq!(v["groesse"], 300_000);
    assert_eq!(dateien_auf_platte(&u), 1);

    let laden = |leser: &'static [u8]| {
        let pfad = format!("/api/dateien/{datei}?leser={}", b64(leser));
        let bob = bob.clone();
        let u = &u;
        async move { u.roh(Method::GET, &pfad, Some(&bob), Body::empty()).await }
    };
    let quittung = |leser: &'static [u8]| {
        let pfad = format!("/api/dateien/{datei}/quittung");
        let bob = bob.clone();
        let u = &u;
        async move {
            u.json(
                Method::POST,
                &pfad,
                Some(&bob),
                Some(json!({ "leser": b64(leser) })),
            )
            .await
        }
    };
    let (s, daten) = laden(b"leser-eins-123456").await;
    assert_eq!((s, daten == inhalt), (StatusCode::OK, true));
    // A download alone does not count (BA-08 T07: only the ack after verification does).
    let (s, _) = laden(b"leser-zwei-123456").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(dateien_auf_platte(&u), 1);
    assert_eq!(quittung(b"leser-eins-123456").await.1["geloescht"], false);
    // Same reader again does not count twice.
    assert_eq!(quittung(b"leser-eins-123456").await.1["geloescht"], false);
    assert_eq!(dateien_auf_platte(&u), 1);
    let (s, daten) = laden(b"leser-zwei-123456").await;
    assert_eq!((s, daten.len()), (StatusCode::OK, inhalt.len()));
    assert_eq!(quittung(b"leser-zwei-123456").await.1["geloescht"], true);
    assert_eq!(
        dateien_auf_platte(&u),
        0,
        "deleted after all recipients acknowledged"
    );
    assert_eq!(
        quittung(b"leser-drei-123456").await.0,
        StatusCode::NOT_FOUND
    );
    let (s, _) = laden(b"leser-drei-123456").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Unknown capability and no session.
    let (s, _) = u
        .roh(
            Method::GET,
            &format!("/api/dateien/{}?leser={}", b64(&[0u8; 32]), b64(&[1u8; 16])),
            Some(&bob),
            Body::empty(),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = u
        .roh(
            Method::POST,
            "/api/dateien?erwartet=1",
            None,
            Body::from("x"),
        )
        .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn datei_zu_gross_wird_verworfen() {
    let u = Umgebung::neu();
    let (alice, _) = u.konto("alice").await;
    let stuecke = (server::dateien::MAX_DATEI / (1024 * 1024) + 1) as usize;
    let strom = futures_util::stream::iter(
        (0..stuecke)
            .map(|_| Ok::<_, std::io::Error>(axum::body::Bytes::from(vec![7u8; 1024 * 1024]))),
    );
    let (s, body) = u
        .roh(
            Method::POST,
            "/api/dateien?erwartet=1",
            Some(&alice),
            Body::from_stream(strom),
        )
        .await;
    assert_eq!(
        s,
        StatusCode::PAYLOAD_TOO_LARGE,
        "{}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(dateien_auf_platte(&u), 0, "partial upload removed");
}

// ---------------------------------------------------------------- expiry

#[tokio::test]
async fn ablauf_nach_vier_tagen_mit_falscher_uhr() {
    let u = Umgebung::neu();
    let adresse = u.starten().await;
    let (alice, _) = u.konto("alice").await;
    let (_bob, bob_g) = u.konto("bob").await;
    let mut ws = Ws::neu(adresse, &alice).await;
    let r = ws
        .rufen(json!({ "typ": "einwerfen", "ziel": "geraet", "postfach": b64(&bob_g.postfach()), "daten": b64(b"nie abgeholt") }))
        .await;
    assert_eq!(r["ok"], true);
    let (s, _) = u
        .roh(
            Method::POST,
            "/api/dateien?erwartet=1",
            Some(&alice),
            Body::from("blob"),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
    let (_, v) = u
        .json(Method::POST, "/api/kontaktcodes", Some(&alice), None)
        .await;
    assert!(v["code"].is_string());
    pakete_hochladen(&u, &alice, 1, true).await;

    // START is 12:00; after 3 days and 11 h (day 3, 23:00) everything undelivered is still there.
    u.uhr.vorstellen(3 * 86_400 + 11 * 3600);
    let b = server::ablauf::aufraeumen(&u.z).await.unwrap();
    assert_eq!((b.nachrichten, b.dateien), (0, 0));
    assert_eq!(b.codes, 1, "contact code (24 h) expired");
    assert_eq!(anzahl_nachrichten(&u), 1);
    assert_eq!(dateien_auf_platte(&u), 1);

    // Day 4 begins: items deposited on day 0 are gone (at most 4 days on the server).
    u.uhr.vorstellen(3600);
    let b = server::ablauf::aufraeumen(&u.z).await.unwrap();
    assert_eq!((b.nachrichten, b.dateien), (1, 1));
    assert_eq!(anzahl_nachrichten(&u), 0);
    assert_eq!(dateien_auf_platte(&u), 0);

    // Key packages after 60 days, sessions after 30 (alice must log in again).
    u.uhr.vorstellen(60 * 86_400);
    let b = server::ablauf::aufraeumen(&u.z).await.unwrap();
    assert_eq!(b.schluesselpakete, 2);
    assert_eq!(b.sitzungen, 2);
}

// ---------------------------------------------------------------- privacy: client IP

async fn herausforderung_von(u: &Umgebung, peer: &str, cf: &str) -> StatusCode {
    let peer: std::net::SocketAddr = format!("{peer}:40000").parse().unwrap();
    let a = Request::post("/api/herausforderung")
        .header("cf-connecting-ip", cf)
        .extension(axum::extract::ConnectInfo(peer))
        .body(Body::empty())
        .unwrap();
    u.app.clone().oneshot(a).await.unwrap().status()
}

#[tokio::test]
async fn cf_connecting_ip_nur_von_cloudflared() {
    let u = Umgebung::mit(|k| k.vertrauter_proxy = Some("10.0.0.1".parse().unwrap()));
    let (max, _) = server::begrenzung::grenze::HERAUSFORDERUNG;
    // Behind cloudflared: each real client has its own limit.
    for i in 0..=max {
        let s = herausforderung_von(&u, "10.0.0.1", &format!("203.0.113.{}", i % 2)).await;
        assert_eq!(s, StatusCode::OK);
    }
    // Direct peer: a spoofed header does not escape the peer's limit.
    for i in 0..max {
        assert_eq!(
            herausforderung_von(&u, "10.0.0.9", &format!("198.51.100.{i}")).await,
            StatusCode::OK
        );
    }
    assert_eq!(
        herausforderung_von(&u, "10.0.0.9", "198.51.100.250").await,
        StatusCode::TOO_MANY_REQUESTS
    );
    // No IP ends up in the database files.
    let mut bytes = Vec::new();
    for endung in ["chat.db", "chat.db-wal"] {
        if let Ok(b) = std::fs::read(u.z.konfig.daten.join(endung)) {
            bytes.extend(b);
        }
    }
    for ip in ["10.0.0.9", "198.51.100", "203.0.113"] {
        assert!(!bytes.windows(ip.len()).any(|w| w == ip.as_bytes()), "{ip}");
    }
}

// ---------------------------------------------------------------- BA-05: client support

#[tokio::test]
async fn name_pruefen_nur_mit_einladung() {
    let u = Umgebung::neu();
    u.konto("alice").await;
    let pruefen = |name: &'static str, einladung: Option<String>| {
        let u = &u;
        async move {
            u.json(
                Method::POST,
                "/api/name",
                None,
                Some(json!({ "name": name, "einladung": einladung })),
            )
            .await
        }
    };
    let (s, v) = pruefen("alice", None).await;
    assert_eq!(
        (s, v["fehler"].as_str()),
        (StatusCode::FORBIDDEN, Some("einladung_ungueltig"))
    );
    let e = u.einladung();
    let (s, v) = pruefen("alice", Some(e.clone())).await;
    assert_eq!((s, v["frei"].as_bool()), (StatusCode::OK, Some(false)));
    let (_, v) = pruefen("bob", Some(e.clone())).await;
    assert_eq!(v["frei"].as_bool(), Some(true));
    let (s, _) = pruefen("B!", Some(e.clone())).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    // Checking does not consume the invite.
    let (s, v, _) = u.registrieren("bob", Some(&e)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
}

#[tokio::test]
async fn konto_loeschen_entfernt_alles() {
    let u = Umgebung::neu();
    let (sitzung, g) = u.konto("alice").await;
    let (s, _) = u
        .json(Method::POST, "/api/einladungen", Some(&sitzung), None)
        .await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, _) = u
        .json(Method::DELETE, "/api/konto", Some(&sitzung), None)
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = u
        .json(Method::GET, "/api/einladungen", Some(&sitzung), None)
        .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = anmelden(&u, &g).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    for t in [
        "konten",
        "geraete",
        "sitzungen",
        "einladungen",
        "geraete_postfaecher",
        "anfrage_postfaecher",
    ] {
        let n: i64 =
            u.z.db()
                .query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))
                .unwrap();
        assert_eq!(n, 0, "{t}");
    }
    // The name is free again.
    let e = u.einladung();
    let (s, v, _) = u.registrieren("alice", Some(&e)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
}

#[tokio::test]
async fn kern_nachweise_werden_akzeptiert() {
    let u = Umgebung::neu();
    let k = kern::sitzung::Sitzung::neu("carla").unwrap();
    let (ed, ml) = k.serverschluessel();
    let credential = k.postfachausweis().unwrap();
    let postfach = hash(&zufall::<32>());
    let h = u.herausforderung().await;
    let (sig_ed, sig_ml) = k
        .registrierung_signieren(&h, &postfach, &credential)
        .unwrap();
    let e = u.einladung();
    let (s, v) = u
        .json(
            Method::POST,
            "/api/konto",
            None,
            Some(json!({
                "name": "carla", "einladung": e, "herausforderung": b64(&h),
                "geraet": {
                    "ed25519": b64(&ed), "mldsa": b64(&ml), "credential": b64(&credential),
                    "postfach": b64(&postfach),
                    "signatur_ed25519": b64(&sig_ed), "signatur_mldsa": b64(&sig_ml),
                }
            })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let h = u.herausforderung().await;
    let (sig_ed, sig_ml) = k.anmeldung_signieren(&h).unwrap();
    let anfrage = |sig_ml: Vec<u8>| {
        json!({
            "ed25519": b64(&ed), "herausforderung": b64(&h),
            "signatur_ed25519": b64(&sig_ed), "signatur_mldsa": b64(&sig_ml),
        })
    };
    let mut kaputt = sig_ml.clone();
    kaputt[0] ^= 1;
    let (s, _) = u
        .json(Method::POST, "/api/anmeldung", None, Some(anfrage(kaputt)))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let h2 = u.herausforderung().await;
    let (sig_ed2, sig_ml2) = k.anmeldung_signieren(&h2).unwrap();
    let (s, v) = u
        .json(
            Method::POST,
            "/api/anmeldung",
            None,
            Some(json!({
                "ed25519": b64(&ed), "herausforderung": b64(&h2),
                "signatur_ed25519": b64(&sig_ed2), "signatur_mldsa": b64(&sig_ml2),
            })),
        )
        .await;
    assert_eq!(
        (s, v["name"].as_str()),
        (StatusCode::OK, Some("carla")),
        "{v}"
    );
}

/// BA-08: a token reads and acknowledges only the epochs it was current in. A member added by a
/// commit neither sees nor counts older items; a removed member (left with the replaced token)
/// sees nothing newer, cannot deposit after its last epoch and cannot delete the mailbox.
#[tokio::test]
async fn gruppe_token_fenster_neue_und_entfernte_mitglieder() {
    let u = Umgebung::neu();
    let adresse = u.starten().await;
    let (alice, _) = u.konto("alice").await;
    let mut a = Ws::neu(adresse, &alice).await;
    let (p, t1, anlegen) = gruppe(1);
    assert_eq!(a.rufen(anlegen).await["ok"], true);
    let t2 = zufall::<32>();
    let einwurf = |t: &[u8; 32], epoche: i64, commit: bool, erwartet: i64, daten: &str| {
        let mut j = json!({ "typ": "einwerfen", "ziel": "gruppe", "postfach": b64(&p), "token": b64(t),
                            "epoche": epoche, "commit": commit, "erwartet": erwartet, "daten": b64(daten.as_bytes()) });
        if commit {
            j["neuer_token"] = json!(b64(&t2));
        }
        j
    };
    let abholen = |t: &[u8; 32], l: &str| json!({ "typ": "abholen", "ziel": "gruppe", "postfach": b64(&p), "token": b64(t), "leser": l });
    let quittieren = |t: &[u8; 32], l: &str, bis: i64| json!({ "typ": "quittieren", "ziel": "gruppe", "postfach": b64(&p), "token": b64(t), "leser": l, "bis": bis });
    let daten = |r: &Value| -> Vec<String> {
        r["eintraege"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["daten"].as_str().unwrap().to_string())
            .collect()
    };

    // Epoch 1: alt (2 readers: x, entfernt). Commit 1→2 removes "entfernt" and adds "neu".
    assert_eq!(a.rufen(einwurf(&t1, 1, false, 2, "alt")).await["seq"], 1);
    assert_eq!(
        a.rufen(einwurf(&t1, 1, true, 2, "commit")).await["epoche"],
        2
    );
    // Epoch 2: neu (2 readers: x, neu).
    assert_eq!(a.rufen(einwurf(&t2, 2, false, 2, "neu")).await["seq"], 3);

    let (x, entfernt, neu) = (
        b64(&zufall::<16>()),
        b64(&zufall::<16>()),
        b64(&zufall::<16>()),
    );
    // The new member sees only epoch 2; its ack does not count for epoch-1 items.
    let r = a.rufen(abholen(&t2, &neu)).await;
    assert_eq!(daten(&r), vec![b64(b"neu")]);
    assert_eq!(a.rufen(quittieren(&t2, &neu, 3)).await["geloescht"], 0);
    // The removed member with the old token: epoch 1 only, `mehr` because later items wait.
    let r = a.rufen(abholen(&t1, &entfernt)).await;
    assert_eq!(daten(&r), vec![b64(b"alt"), b64(b"commit")]);
    assert_eq!(r["mehr"], true);
    assert_eq!(a.rufen(quittieren(&t1, &entfernt, 3)).await["geloescht"], 0);
    // It cannot deposit after its last epoch, nor delete the mailbox.
    assert_eq!(
        a.rufen(einwurf(&t1, 2, false, 2, "spaet")).await["fehler"],
        "epoche_veraltet"
    );
    let loeschen = json!({ "typ": "gruppe_loeschen", "postfach": b64(&p), "token": b64(&t1) });
    assert_eq!(a.rufen(loeschen).await["fehler"], "nicht_gefunden");
    // The remaining member x reads both epochs (old token first, then the new one): only now
    // every item has its expected acks.
    let r = a.rufen(abholen(&t1, &x)).await;
    assert_eq!(daten(&r).len(), 2);
    assert_eq!(a.rufen(quittieren(&t1, &x, 2)).await["geloescht"], 2);
    let r = a.rufen(abholen(&t2, &x)).await;
    assert_eq!(daten(&r), vec![b64(b"neu")]);
    assert_eq!(a.rufen(quittieren(&t2, &x, 3)).await["geloescht"], 1);
    assert_eq!(anzahl_nachrichten(&u), 0);
}

// ---------------------------------------------------------------- devices and linking (BA-09)

impl Umgebung {
    /// Registers `g` as a further device with `ticket`; returns (status, body).
    async fn geraet_hinzufuegen(&self, g: &Geraet, ticket: &[u8; 32]) -> (StatusCode, Value) {
        self.geraet_hinzufuegen_mit(g, ticket, |_| Value::Null)
            .await
    }

    async fn geraet_hinzufuegen_mit(
        &self,
        g: &Geraet,
        ticket: &[u8; 32],
        attest: impl Fn(&[u8]) -> Value,
    ) -> (StatusCode, Value) {
        let h = self.herausforderung().await;
        let credential = b"credential:weiteres".to_vec();
        let n = server::geraete::geraet_nachricht(&h, &g.postfach(), &credential, ticket);
        self.json(
            Method::POST,
            "/api/geraete",
            None,
            Some(json!({
                "ticket": b64(ticket),
                "herausforderung": b64(&h),
                "geraet": {
                    "ed25519": b64(&g.ed_pk),
                    "mldsa": b64(g.ml.verification_key.as_slice()),
                    "credential": b64(&credential),
                    "postfach": b64(&g.postfach()),
                    "signatur_ed25519": b64(&g.ed(&n)),
                    "signatur_mldsa": b64(&g.mldsa(&n)),
                },
                "attestierung": attest(&n),
            })),
        )
        .await
    }

    /// `DELETE /api/geraete/{id}` signed by device `g` (BA-21 T06).
    async fn entfernen_signiert(
        &self,
        sitzung: &str,
        g: &Geraet,
        id: i64,
        loeschbefehl: Option<&[u8]>,
    ) -> (StatusCode, Value) {
        let h = self.herausforderung().await;
        let n = server::geraete::entfernen_nachricht(&h, id);
        self.json(
            Method::DELETE,
            &format!("/api/geraete/{id}"),
            Some(sitzung),
            Some(json!({
                "herausforderung": b64(&h),
                "signatur_ed25519": b64(&g.ed(&n)),
                "signatur_mldsa": b64(&g.mldsa(&n)),
                "loeschbefehl": loeschbefehl.map(b64),
            })),
        )
        .await
    }

    async fn ticket(&self, sitzung: &str) -> [u8; 32] {
        let (s, v) = self
            .json(Method::POST, "/api/geraete/ticket", Some(sitzung), None)
            .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        server::aus_b64_fest(v["ticket"].as_str().unwrap()).unwrap()
    }
}

#[tokio::test]
async fn geraet_hinzufuegen_liste_entfernen() {
    let u = Umgebung::neu();
    let (s1, g1) = u.konto("alice").await;
    let (sb, _) = u.konto("bert").await;
    let g2 = g1.weiteres();

    // Without a ticket, with a foreign account key or a reused ticket: refused.
    let (s, _) = u.geraet_hinzufuegen(&g2, &zufall::<32>()).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let t = u.ticket(&s1).await;
    let (s, _) = u.geraet_hinzufuegen(&Geraet::neu(), &t).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = u.geraet_hinzufuegen(&g2, &t).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "ticket is single use");
    // A ticket expires after 10 minutes.
    let t = u.ticket(&s1).await;
    u.uhr.vorstellen(server::geraete::TICKET_SEKUNDEN + 1);
    let (s, _) = u.geraet_hinzufuegen(&g2, &t).await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    let t = u.ticket(&s1).await;
    let (s, v) = u.geraet_hinzufuegen(&g2, &t).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["name"], "alice");
    let s2 = v["sitzung"].as_str().unwrap().to_string();
    // The new device logs in with its own device key and the shared account key.
    assert_eq!(anmelden(&u, &g2).await.0, StatusCode::OK);

    let (s, v) = u.json(Method::GET, "/api/geraete", Some(&s2), None).await;
    assert_eq!(s, StatusCode::OK);
    let liste = v["geraete"].as_array().unwrap();
    assert_eq!(liste.len(), 2);
    assert_eq!(liste[0]["dieses"], false);
    assert_eq!(liste[1]["dieses"], true);
    assert_eq!(liste[1]["ausweis"], b64(b"credential:weiteres"));

    // The directory returns one key package per device of the account.
    pakete_hochladen(&u, &s1, 2, false).await;
    pakete_hochladen(&u, &s2, 2, false).await;
    let (s, v) = u
        .json(Method::GET, "/api/schluesselpakete/alice", Some(&sb), None)
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["geraete"].as_array().unwrap().len(), 2);
    // Own account: the other devices only.
    let (_, v) = u
        .json(Method::GET, "/api/schluesselpakete/alice", Some(&s1), None)
        .await;
    assert_eq!(v["geraete"].as_array().unwrap().len(), 1);

    // Removing: not a foreign one; afterwards the session is gone.
    let id1 = liste[0]["id"].as_i64().unwrap();
    let id2 = liste[1]["id"].as_i64().unwrap();
    let pfad = |id: i64| format!("/api/geraete/{id}");
    assert_eq!(
        u.json(Method::DELETE, &pfad(id2), Some(&sb), None).await.0,
        StatusCode::NOT_FOUND
    );
    // Another device needs a command signed by the calling device (BA-21 T06).
    let (s, v) = u.json(Method::DELETE, &pfad(id2), Some(&s1), None).await;
    assert_eq!(
        (s, v["fehler"].as_str()),
        (StatusCode::FORBIDDEN, Some("signatur_ungueltig"))
    );
    assert_eq!(
        u.entfernen_signiert(&s1, &Geraet::neu(), id2, None).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        u.entfernen_signiert(&s1, &g1, id2, None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        u.json(Method::GET, "/api/geraete", Some(&s2), None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(anmelden(&u, &g2).await.0, StatusCode::FORBIDDEN);
    let (_, v) = u
        .json(Method::GET, "/api/schluesselpakete/alice", Some(&sb), None)
        .await;
    assert_eq!(v["geraete"].as_array().unwrap().len(), 1);

    // A device may remove itself (emergency wipe, BA-19): its session ends with it.
    assert_eq!(
        u.json(Method::DELETE, &pfad(id1), Some(&s1), None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        u.json(Method::GET, "/api/geraete", Some(&s1), None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(anmelden(&u, &g1).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn geraete_hoechstzahl() {
    let u = Umgebung::neu();
    let (s1, g1) = u.konto("alice").await;
    for _ in 1..server::geraete::MAX_GERAETE {
        let t = u.ticket(&s1).await;
        assert_eq!(
            u.geraet_hinzufuegen(&g1.weiteres(), &t).await.0,
            StatusCode::CREATED
        );
    }
    let (s, v) = u
        .json(Method::POST, "/api/geraete/ticket", Some(&s1), None)
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(v["fehler"], "geraete_max");
}

#[tokio::test]
async fn kopplungskanal_einmalig_und_befristet() {
    let u = Umgebung::neu();
    let (s1, _) = u.konto("alice").await;
    let kanal = b64(&zufall::<16>());
    let pfad = format!("/api/kopplung/{kanal}");
    let paket = || Body::from(vec![7u8; 5000]);
    assert_eq!(
        u.roh(Method::PUT, &pfad, None, paket()).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        u.roh(Method::GET, &pfad, None, Body::empty()).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        u.roh(Method::PUT, &pfad, Some(&s1), paket()).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        u.roh(Method::PUT, &pfad, Some(&s1), paket()).await.0,
        StatusCode::CONFLICT
    );
    let (s, b) = u.roh(Method::GET, &pfad, None, Body::empty()).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(b, vec![7u8; 5000]);
    assert_eq!(
        u.roh(Method::GET, &pfad, None, Body::empty()).await.0,
        StatusCode::NO_CONTENT
    );
    // Expiry; malformed channel; size limit.
    assert_eq!(
        u.roh(Method::PUT, &pfad, Some(&s1), paket()).await.0,
        StatusCode::NO_CONTENT
    );
    u.uhr.vorstellen(server::kopplung::KOPPLUNG_SEKUNDEN + 1);
    assert_eq!(
        u.roh(Method::GET, &pfad, None, Body::empty()).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        u.roh(Method::PUT, "/api/kopplung/kurz", Some(&s1), paket())
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    let gross = Body::from(vec![0u8; server::kopplung::MAX_PAKET + 1]);
    assert_eq!(
        u.roh(Method::PUT, &pfad, Some(&s1), gross).await.0,
        StatusCode::PAYLOAD_TOO_LARGE
    );
}

// ---------------------------------------------------------------- push (BA-09)

/// Requests received by the mock push service: (path, authorization, ttl, body length).
type Empfangen = Arc<std::sync::Mutex<Vec<(String, String, String, usize)>>>;

/// Local push service: `/weg…` answers 410 (subscription gone), everything else 201.
async fn pushdienst() -> (String, Empfangen) {
    use axum::http::HeaderMap;
    let liste: Empfangen = Arc::default();
    let l = liste.clone();
    let app = Router::new().fallback(
        move |uri: axum::http::Uri, kopf: HeaderMap, body: axum::body::Bytes| {
            let l = l.clone();
            async move {
                let k = |n: &str| {
                    kopf.get(n)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .to_string()
                };
                let pfad = uri.path().to_string();
                let status = if pfad.starts_with("/weg") {
                    StatusCode::GONE
                } else {
                    StatusCode::CREATED
                };
                l.lock()
                    .unwrap()
                    .push((pfad, k("authorization"), k("ttl"), body.len()));
                status
            }
        },
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let adresse = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{adresse}"), liste)
}

async fn warten_auf(liste: &Empfangen, n: usize) {
    for _ in 0..100 {
        if liste.lock().unwrap().len() >= n {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("expected {n} pushes, got {:?}", liste.lock().unwrap());
}

#[tokio::test]
async fn push_leer_gedrosselt_und_nicht_nach_entfernen() {
    let u = Umgebung::mit(|k| {
        k.vapid = Some(Arc::new(
            server::push::Vapid::lesen(
                "AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA",
                "https://chat.example".into(),
            )
            .unwrap(),
        ));
        k.push_lokal = true;
    });
    let adresse = u.starten().await;
    let (dienst, empfangen) = pushdienst().await;
    let (s1, g1) = u.konto("alice").await;
    let (sb, _) = u.konto("bert").await;
    let t = u.ticket(&s1).await;
    let (s, v) = u.geraet_hinzufuegen(&g1.weiteres(), &t).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let s2 = v["sitzung"].as_str().unwrap().to_string();

    let (s, v) = u.json(Method::GET, "/api/push", None, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["vapid"].as_str().unwrap().len(), 87);
    // Only endpoints of known push services (here: the local test service).
    let abo = |ziel: String| Some(json!({ "art": "webpush", "ziel": ziel }));
    for falsch in [
        "https://evil.example/x",
        "https://fcm.googleapis.com.evil.example/x",
        "file:///etc/passwd",
    ] {
        let (s, _) = u
            .json(Method::PUT, "/api/push", Some(&s1), abo(falsch.into()))
            .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{falsch}");
    }
    // Sound choice (BA-30): only the known values.
    let mit_ton =
        |ton: &str| Some(json!({ "art": "webpush", "ziel": format!("{dienst}/ton"), "ton": ton }));
    let (s, _) = u
        .json(Method::PUT, "/api/push", Some(&s1), mit_ton("laut"))
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    for ton in ["eigen", "aus", "standard"] {
        let (s, _) = u
            .json(Method::PUT, "/api/push", Some(&s1), mit_ton(ton))
            .await;
        assert_eq!(s, StatusCode::NO_CONTENT, "{ton}");
    }
    for (sitzung, pfad) in [(&s1, "/weg1"), (&s2, "/g2")] {
        let (s, _) = u
            .json(
                Method::PUT,
                "/api/push",
                Some(sitzung),
                abo(format!("{dienst}{pfad}")),
            )
            .await;
        assert_eq!(s, StatusCode::NO_CONTENT);
    }

    // Both devices of alice read the group once (that registers the wake-up), then go offline.
    let (p, tk, anlegen) = gruppe(1);
    let abholen = json!({ "typ": "abholen", "ziel": "gruppe", "postfach": b64(&p), "token": b64(&tk), "leser": b64(&zufall::<16>()) });
    {
        let mut a1 = Ws::neu(adresse, &s1).await;
        let mut a2 = Ws::neu(adresse, &s2).await;
        assert_eq!(a1.rufen(anlegen).await["ok"], true);
        assert_eq!(a1.rufen(abholen.clone()).await["ok"], true);
        assert_eq!(a2.rufen(abholen.clone()).await["ok"], true);
    }
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let mut b = Ws::neu(adresse, &sb).await;
    let einwurf = json!({ "typ": "einwerfen", "ziel": "gruppe", "postfach": b64(&p), "token": b64(&tk),
                          "epoche": 1, "commit": false, "erwartet": 3, "daten": b64(b"geheimer Inhalt") });
    let r = b.rufen(einwurf.clone()).await;
    assert_eq!(r["ok"], true, "{r}");
    warten_auf(&empfangen, 2).await;
    {
        let l = empfangen.lock().unwrap();
        let g2 = l.iter().find(|e| e.0 == "/g2").expect("device 2 woken");
        assert_eq!(g2.3, 0, "push body must be empty");
        assert!(g2.1.starts_with("vapid t="), "{}", g2.1);
        assert_eq!(g2.2, "345600");
    }
    // 410 from the push service: the subscription of device 1 is gone.
    let abos = |u: &Umgebung| -> i64 {
        u.z.db()
            .query_row("SELECT COUNT(*) FROM push_abos", [], |r| r.get(0))
            .unwrap()
    };
    for _ in 0..50 {
        if abos(&u) == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(abos(&u), 1);

    // Throttled: a second deposit right away wakes nobody.
    assert_eq!(b.rufen(einwurf.clone()).await["ok"], true);
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(empfangen.lock().unwrap().len(), 2);

    // FE-09: nothing new to see → no push: marked `still`, or from the own account's other
    // device (also old clients, which send no mark).
    u.uhr.vorstellen(server::push::MINDESTABSTAND + 1);
    let mut still = einwurf.clone();
    still["still"] = json!(true);
    assert_eq!(b.rufen(still).await["ok"], true);
    {
        let mut a1 = Ws::neu(adresse, &s1).await;
        assert_eq!(a1.rufen(einwurf.clone()).await["ok"], true);
    }
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(empfangen.lock().unwrap().len(), 2);

    // Online on a WebSocket: no push (the `neu` hint suffices).
    u.uhr.vorstellen(server::push::MINDESTABSTAND + 1);
    {
        let _a2 = Ws::neu(adresse, &s2).await;
        assert_eq!(b.rufen(einwurf.clone()).await["ok"], true);
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert_eq!(empfangen.lock().unwrap().len(), 2);
    }
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;

    // Muted on device 2 (BA-30, AU-30): its fetch carries `stumm`, a deposit wakes nobody.
    let abholen_mit = |stumm: bool| {
        let mut f = abholen.clone();
        f["stumm"] = json!(stumm);
        f
    };
    u.uhr.vorstellen(server::push::MINDESTABSTAND + 1);
    {
        let mut a2 = Ws::neu(adresse, &s2).await;
        assert_eq!(a2.rufen(abholen_mit(true)).await["ok"], true);
    }
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert_eq!(b.rufen(einwurf.clone()).await["ok"], true);
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(empfangen.lock().unwrap().len(), 2);
    // Unmuted: woken again.
    {
        let mut a2 = Ws::neu(adresse, &s2).await;
        assert_eq!(a2.rufen(abholen_mit(false)).await["ok"], true);
    }
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert_eq!(b.rufen(einwurf.clone()).await["ok"], true);
    warten_auf(&empfangen, 3).await;

    // FE-09: a commit (here: key update) wakes nobody, also without the `still` mark.
    u.uhr.vorstellen(server::push::MINDESTABSTAND + 1);
    let mut commit = einwurf.clone();
    commit["commit"] = json!(true);
    let tk2 = zufall::<32>();
    commit["neuer_token"] = json!(b64(&tk2));
    let r = b.rufen(commit).await;
    assert_eq!(r["ok"], true, "{r}");
    let mut einwurf = einwurf;
    einwurf["epoche"] = r["epoche"].clone();
    einwurf["token"] = json!(b64(&tk2));
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(empfangen.lock().unwrap().len(), 3);

    // Removed device: subscription and wake-ups are gone, nothing is sent any more.
    u.uhr.vorstellen(server::push::MINDESTABSTAND + 1);
    let (_, v) = u.json(Method::GET, "/api/geraete", Some(&s1), None).await;
    let id2 = v["geraete"][1]["id"].as_i64().unwrap();
    assert_eq!(
        u.entfernen_signiert(&s1, &g1, id2, None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(abos(&u), 0);
    let r = b.rufen(einwurf).await;
    assert_eq!(r["ok"], true, "{r}");
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(empfangen.lock().unwrap().len(), 3);
    let wecker: i64 =
        u.z.db()
            .query_row("SELECT COUNT(*) FROM push_wecker", [], |r| r.get(0))
            .unwrap();
    assert_eq!(wecker, 0);
}

#[tokio::test]
async fn meldungen_nur_chiffrat_begrenzt_und_fuer_betreiber_lesbar() {
    let u = Umgebung::neu();
    let (s1, _) = u.konto("alice").await;
    let melden = |daten: String| Some(json!({ "daten": daten }));
    // Without a session: refused.
    let (s, _) = u
        .json(
            Method::POST,
            "/api/meldungen",
            None,
            melden(server::b64(b"x")),
        )
        .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    // Empty, not base64, too large: refused.
    for falsch in [
        String::new(),
        "%%%".into(),
        server::b64(&vec![7; server::meldungen::MAX_MELDUNG + 1]),
    ] {
        let (s, _) = u
            .json(Method::POST, "/api/meldungen", Some(&s1), melden(falsch))
            .await;
        assert!(
            s == StatusCode::BAD_REQUEST || s == StatusCode::PAYLOAD_TOO_LARGE,
            "{s}"
        );
    }
    let chiffrat = vec![0xA5; 3000];
    let (s, v) = u
        .json(
            Method::POST,
            "/api/meldungen",
            Some(&s1),
            melden(server::b64(&chiffrat)),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    // Stored: ciphertext and day only, no account or device link.
    let spalten: Vec<String> =
        u.z.db()
            .prepare("SELECT name FROM pragma_table_info('meldungen')")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
    assert_eq!(spalten, ["id", "daten", "tag"]);
    let liste = server::meldungen::liste(&u.z).unwrap();
    let teile: Vec<&str> = liste.split(' ').collect();
    assert_eq!(teile[0], "1");
    assert_eq!(server::aus_b64(teile[2]).unwrap(), chiffrat);
    assert!(server::meldungen::loeschen(&u.z, 1).unwrap());
    assert_eq!(server::meldungen::liste(&u.z).unwrap(), "");
    // At most 10 attempts per account and day (refused ones count: 4 so far).
    for i in 0..6 {
        let (s, _) = u
            .json(
                Method::POST,
                "/api/meldungen",
                Some(&s1),
                melden(server::b64(&[i])),
            )
            .await;
        assert_eq!(s, StatusCode::NO_CONTENT);
    }
    let (s, _) = u
        .json(
            Method::POST,
            "/api/meldungen",
            Some(&s1),
            melden(server::b64(&[1])),
        )
        .await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
}

// ---------------------------------------------------------------- attestation (BA-21)

/// Test verifier: accepts `{art: "test", daten: b64(SHA-256(message))}`, i.e. only an
/// attestation made for exactly this registration/pairing message.
#[derive(Debug)]
struct TestPruefer;

impl server::attest::Pruefer for TestPruefer {
    fn pruefen<'a>(
        &'a self,
        n: &'a server::attest::Nachweis,
        nachricht: [u8; 32],
        _: u64,
    ) -> server::attest::Zukunft<'a> {
        Box::pin(async move {
            if n.art == "test" && n.daten == b64(&nachricht) {
                Ok(server::attest::Stufe::Geprueft)
            } else {
                Err("test")
            }
        })
    }
}

fn echt(n: &[u8]) -> Value {
    json!({ "art": "test", "daten": b64(&hash(n)) })
}

fn mit_attestierung(geheim: [u8; 64]) -> impl FnOnce(&mut Konfig) {
    move |k| {
        k.attestierung = true;
        k.pruefer = Arc::new(TestPruefer);
        k.geraeteschluessel = Some(Arc::new(
            server::bestaetigung::Schluessel::aus_geheimnis(&geheim).unwrap(),
        ));
    }
}

fn stufe(u: &Umgebung, name: &str) -> Vec<(Option<String>, Option<Vec<u8>>)> {
    u.z.db()
        .prepare(
            "SELECT g.stufe, g.bestaetigung FROM geraete g JOIN konten k ON k.id = g.konto
             WHERE k.name = ?1 ORDER BY g.id",
        )
        .unwrap()
        .query_map([name], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[tokio::test]
async fn registrierung_nur_mit_attestierung() {
    let geheim = zufall::<64>();
    let u = Umgebung::mit(mit_attestierung(geheim));
    let e = u.einladung();
    // Without a valid invite the attestation is never looked at (no Play Integrity quota).
    let (s, v, _) = u.registrieren("anna", Some("falsch")).await;
    assert_eq!(
        (s, v["fehler"].as_str()),
        (StatusCode::FORBIDDEN, Some("einladung_ungueltig"))
    );
    // A manipulated client without attestation: refused, the invite is not used up.
    let (s, v, _) = u.registrieren("anna", Some(&e)).await;
    assert_eq!(
        (s, v["fehler"].as_str()),
        (StatusCode::FORBIDDEN, Some("attestierung_fehlt"))
    );
    // An attestation for another message (replayed, other challenge or keys): refused.
    let (s, v, _) = u
        .registrieren_mit("anna", Some(&e), |_| echt(b"andere nachricht"))
        .await;
    assert_eq!(
        (s, v["fehler"].as_str()),
        (StatusCode::FORBIDDEN, Some("attestierung_ungueltig"))
    );
    let (s, v, _) = u
        .registrieren_mit(
            "anna",
            Some(&e),
            |n| json!({"art": "apple", "daten": b64(&hash(n))}),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    assert_eq!(stufe(&u, "anna").len(), 0);

    let (s, v, g1) = u.registrieren_mit("anna", Some(&e), echt).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let s1 = v["sitzung"].as_str().unwrap().to_string();
    // Only the level and its confirmation are stored; the confirmation verifies in kern.
    let o = kern::release::oeffentlich(&geheim).unwrap();
    let st = stufe(&u, "anna");
    assert_eq!(st[0].0.as_deref(), Some("app"));
    assert_eq!(
        kern::geraetebestaetigung::pruefen(&o, b"credential:anna", st[0].1.as_ref().unwrap())
            .unwrap(),
        kern::geraetebestaetigung::Stufe::App
    );

    // Pairing: without or with a foreign attestation refused, with one accepted.
    let g2 = g1.weiteres();
    let t = u.ticket(&s1).await;
    let (s, v) = u.geraet_hinzufuegen(&g2, &t).await;
    assert_eq!(
        (s, v["fehler"].as_str()),
        (StatusCode::FORBIDDEN, Some("attestierung_fehlt"))
    );
    let t = u.ticket(&s1).await;
    let (s, _) = u.geraet_hinzufuegen_mit(&g2, &t, |_| echt(b"x")).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let t = u.ticket(&s1).await;
    let (s, v) = u.geraet_hinzufuegen_mit(&g2, &t, echt).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");

    // Contacts see each device with its confirmation in the directory.
    let (sb, _) = {
        let e = u.einladung();
        let (s, v, g) = u.registrieren_mit("bert", Some(&e), echt).await;
        assert_eq!(s, StatusCode::CREATED);
        (v["sitzung"].as_str().unwrap().to_string(), g)
    };
    let (s, v) = u
        .json(Method::GET, "/api/verzeichnis/anna", Some(&sb), None)
        .await;
    assert_eq!(s, StatusCode::OK);
    let ausweise = v["ausweise"].as_array().unwrap();
    let best = v["bestaetigungen"].as_array().unwrap();
    assert_eq!((ausweise.len(), best.len()), (2, 2));
    for (a, b) in ausweise.iter().zip(best) {
        let a = server::aus_b64(a.as_str().unwrap()).unwrap();
        let b = server::aus_b64(b.as_str().unwrap()).unwrap();
        kern::geraetebestaetigung::pruefen(&o, &a, &b).unwrap();
    }
    let (_, v) = u.json(Method::GET, "/api/geraete", Some(&s1), None).await;
    assert_eq!(v["geraete"][1]["stufe"], "app");
    assert!(v["geraete"][1]["bestaetigung"].is_string());
}

#[tokio::test]
async fn schalter_aus_ohne_attestierung() {
    let u = Umgebung::mit(|k| {
        mit_attestierung(zufall::<64>())(k);
        k.attestierung = false;
    });
    let e = u.einladung();
    let (s, _, _) = u.registrieren("anna", Some(&e)).await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(stufe(&u, "anna"), vec![(None, None)]);
    // An invalid attestation does not block, it only gives no level.
    let e = u.einladung();
    let (s, _, _) = u.registrieren_mit("bert", Some(&e), |_| echt(b"x")).await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(stufe(&u, "bert"), vec![(None, None)]);
}

#[tokio::test]
async fn bestaetigung_nachgetragen_beim_start() {
    let verzeichnis = tempfile::tempdir().unwrap();
    let mut k = Konfig {
        daten: verzeichnis.path().join("daten"),
        ..Konfig::default()
    };
    k.attestierung = true;
    k.pruefer = Arc::new(TestPruefer);
    let z = Zustand::oeffnen(k.clone(), Arc::new(TestUhr::neu(START))).unwrap();
    {
        let u = Umgebung {
            z: z.clone(),
            uhr: Arc::new(TestUhr::neu(START)),
            app: server::app(z.clone()),
            _verzeichnis: tempfile::tempdir().unwrap(),
        };
        let e = u.einladung();
        assert_eq!(
            u.registrieren_mit("anna", Some(&e), echt).await.0,
            StatusCode::CREATED
        );
        assert_eq!(stufe(&u, "anna")[0].1, None);
    }
    drop(z);
    let geheim = zufall::<64>();
    k.geraeteschluessel = Some(Arc::new(
        server::bestaetigung::Schluessel::aus_geheimnis(&geheim).unwrap(),
    ));
    let z = Zustand::oeffnen(k, Arc::new(TestUhr::neu(START))).unwrap();
    let b: Vec<u8> = z
        .db()
        .query_row("SELECT bestaetigung FROM geraete", [], |r| r.get(0))
        .unwrap();
    kern::geraetebestaetigung::pruefen(
        &kern::release::oeffentlich(&geheim).unwrap(),
        b"credential:anna",
        &b,
    )
    .unwrap();
}

#[tokio::test]
async fn entfernen_mit_loeschauftrag() {
    let u = Umgebung::neu();
    let (s1, g1) = u.konto("anna").await;
    let g2 = g1.weiteres();
    let t = u.ticket(&s1).await;
    let (_, v) = u.geraet_hinzufuegen(&g2, &t).await;
    let s2 = v["sitzung"].as_str().unwrap().to_string();
    let (_, v) = u.json(Method::GET, "/api/geraete", Some(&s1), None).await;
    let id2 = v["geraete"][1]["id"].as_i64().unwrap();
    // A stolen session token alone cannot remove another device.
    assert_eq!(
        u.json(
            Method::DELETE,
            &format!("/api/geraete/{id2}"),
            Some(&s1),
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    // A device of another account signing with its own keys: refused.
    let (sb, gb) = u.konto("bert").await;
    assert_eq!(
        u.entfernen_signiert(&s1, &gb, id2, None).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        u.entfernen_signiert(&sb, &gb, id2, None).await.0,
        StatusCode::NOT_FOUND
    );
    let befehl = vec![5u8; 3390];
    let (s, v) = u.entfernen_signiert(&s1, &g1, id2, Some(&befehl)).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    assert_eq!(
        u.json(Method::GET, "/api/geraete", Some(&s2), None).await.0,
        StatusCode::UNAUTHORIZED
    );
    // The lost device's login yields the wipe command – only with its keys.
    let (s, v) = anmelden(&u, &g2).await;
    assert_eq!(s, StatusCode::GONE);
    assert_eq!(v["fehler"], "geraet_entfernt");
    assert_eq!(
        server::aus_b64(v["loeschbefehl"].as_str().unwrap()).unwrap(),
        befehl
    );
    let mut fremd = Geraet::neu();
    fremd.ed_pk = g2.ed_pk;
    assert_eq!(anmelden(&u, &fremd).await.0, StatusCode::FORBIDDEN);
    // Kept LOESCHAUFTRAG_TAGE days.
    u.uhr
        .vorstellen((server::geraete::LOESCHAUFTRAG_TAGE as u64 + 2) * 86_400);
    server::ablauf::aufraeumen(&u.z).await.unwrap();
    assert_eq!(anmelden(&u, &g2).await.0, StatusCode::FORBIDDEN);
    // Self-removal still needs no signature (emergency wipe).
    let (_, v) = anmelden(&u, &g1).await;
    let s1 = v["sitzung"].as_str().unwrap().to_string();
    let (_, v) = u.json(Method::GET, "/api/geraete", Some(&s1), None).await;
    let id1 = v["geraete"][0]["id"].as_i64().unwrap();
    assert_eq!(
        u.json(
            Method::DELETE,
            &format!("/api/geraete/{id1}"),
            Some(&s1),
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn konto_loeschen_entfernt_loeschauftraege() {
    let u = Umgebung::neu();
    let (s1, g1) = u.konto("anna").await;
    let g2 = g1.weiteres();
    let t = u.ticket(&s1).await;
    u.geraet_hinzufuegen(&g2, &t).await;
    let (_, v) = u.json(Method::GET, "/api/geraete", Some(&s1), None).await;
    let id2 = v["geraete"][1]["id"].as_i64().unwrap();
    let (s, _) = u.entfernen_signiert(&s1, &g1, id2, Some(&[5u8; 64])).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let anzahl = |u: &Umgebung| -> i64 {
        u.z.db()
            .query_row("SELECT COUNT(*) FROM loeschauftraege", [], |r| r.get(0))
            .unwrap()
    };
    assert_eq!(anzahl(&u), 1);
    // Deleting the account also drops its queued wipe commands (deletion promise).
    let (s, _) = u.json(Method::DELETE, "/api/konto", Some(&s1), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(anzahl(&u), 0);
    assert_eq!(anmelden(&u, &g2).await.0, StatusCode::FORBIDDEN);
}
