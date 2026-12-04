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
            web: verzeichnis.path().join("web"),
            ..Konfig::default()
        };
        anpassen(&mut konfig);
        let uhr = Arc::new(TestUhr::neu(START));
        let z = Zustand::oeffnen(konfig.clone(), uhr.clone()).unwrap();
        let app = server::app(z.clone(), &konfig.web);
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
                    }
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
    postfach_token: [u8; 32],
}

impl Geraet {
    fn neu() -> Self {
        let ed_sk = zufall::<32>();
        let mut ed_pk = [0u8; 32];
        libcrux_ed25519::secret_to_public(&mut ed_pk, &ed_sk);
        Self {
            ed_sk,
            ed_pk,
            ml: mldsa::generate_key_pair(zufall::<32>()),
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
