//! T06: transport, error mapping, challenge login and relay login against the real server.
mod gemeinsam;

use std::sync::Arc;

use gemeinsam::Testserver;
use klient::Klient;
use klient::api::{Api, NeuesGeraet};
use klient::netz::{Direkt, Methode, Transport};
use klient::sitzung::anmelden_mit;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn api(s: &Testserver) -> Api {
    Api::neu(Arc::new(Direkt::neu(&s.basis).unwrap()) as Arc<dyn Transport>)
}

#[tokio::test(flavor = "multi_thread")]
async fn registrierung_anmeldung_und_relais() {
    let s = Testserver::starten().await;
    let api = api(&s);

    // Error codes map to German texts.
    let f = api
        .roh(Methode::Get, "/api/geraete", None, None)
        .await
        .unwrap_err();
    assert_eq!(f.code(), Some("nicht_angemeldet"));
    assert_eq!(
        f.text(),
        "Die Anmeldung ist abgelaufen. Bitte erneut entsperren."
    );

    let kern = kern::sitzung::Sitzung::neu("anna").unwrap();
    let token = [7u8; 32];
    let postfach: [u8; 32] = Sha256::digest(token).into();
    let credential = kern.postfachausweis().unwrap();
    let (ed25519, mldsa) = kern.serverschluessel();
    let h = api.herausforderung().await.unwrap();
    let signatur = kern
        .registrierung_signieren(&h, &postfach, &credential)
        .unwrap();
    let g = NeuesGeraet {
        ed25519,
        mldsa,
        credential,
        postfach,
        signatur,
    };
    let f = api
        .registrieren("anna", "falsch", &h, &g, None)
        .await
        .unwrap_err();
    assert_eq!(f.code(), Some("einladung_ungueltig"));
    let h = api.herausforderung().await.unwrap();
    let signatur = kern
        .registrierung_signieren(&h, &postfach, &g.credential)
        .unwrap();
    let g = NeuesGeraet { signatur, ..g };
    api.registrieren("anna", &s.einladung(), &h, &g, None)
        .await
        .unwrap();

    // Challenge login gives a working session.
    let sitzung = anmelden_mit(&api, &kern).await.unwrap();
    let v = api
        .roh(Methode::Get, "/api/geraete", Some(&sitzung), None)
        .await
        .unwrap();
    assert_eq!(v["geraete"].as_array().unwrap().len(), 1);

    // Relay socket: `anmelden` with the session, then a request.
    let mut k = api.transport().kanal("/api/ws").await.unwrap();
    k.senden(json!({"id": 0, "typ": "anmelden", "sitzung": sitzung}).to_string())
        .await
        .unwrap();
    let v: Value = serde_json::from_str(&k.empfangen().await.unwrap()).unwrap();
    assert_eq!(v["ok"], true, "{v}");
    k.senden(json!({"id": 1, "typ": "abholen", "ziel": "anfrage"}).to_string())
        .await
        .unwrap();
    let v: Value = serde_json::from_str(&k.empfangen().await.unwrap()).unwrap();
    assert_eq!(v["id"], 1, "{v}");
}

/// Real TLS with the OS trust store (needs internet; run with `--ignored`).
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn tls_gegen_produktion() {
    let api = Api::neu(
        Arc::new(Direkt::neu("https://chat.marlonmagdich.de").unwrap()) as Arc<dyn Transport>,
    );
    let v = api
        .roh(Methode::Get, "/api/gesundheit", None, None)
        .await
        .unwrap();
    assert_eq!(v["ok"], true);
    let mut k = api.transport().kanal("/api/ws").await.unwrap();
    k.senden(json!({"id": 0, "typ": "anmelden", "sitzung": "x"}).to_string())
        .await
        .unwrap();
    let v: Value = serde_json::from_str(&k.empfangen().await.unwrap()).unwrap();
    assert_eq!(v["fehler"], "nicht_angemeldet", "{v}");
}

#[test]
fn https_transport_baut() {
    assert!(Direkt::neu("https://chat.marlonmagdich.de").is_ok());
    assert!(Direkt::neu("ftp://x").is_err());
}

/// D-34: without an onion address only a local test server; the real server never directly.
#[test]
fn ohne_onion_nur_lokaler_testserver() {
    use klient::netz::http::ist_lokal;
    for a in [
        "http://127.0.0.1:9",
        "http://localhost:8080",
        "https://[::1]:443/",
    ] {
        assert!(ist_lokal(a), "{a}");
        assert!(Direkt::lokal(a).is_ok(), "{a}");
    }
    for a in [
        "https://chat.marlonmagdich.de",
        "http://10.0.0.1",
        "http://127.0.0.1.nip.io",
        "x",
    ] {
        assert!(!ist_lokal(a), "{a}");
        assert!(Direkt::lokal(a).is_err(), "{a}");
    }
    let d = tempfile::tempdir().unwrap();
    let v = d.path().to_string_lossy().to_string();
    assert!(
        Klient::neu(
            "https://chat.marlonmagdich.de".into(),
            None,
            v.clone(),
            None,
            None,
            None
        )
        .is_err()
    );
    let k = Klient::neu("http://127.0.0.1:9".into(), None, v, None, None, None).unwrap();
    assert_eq!(k.tor_status().phase, klient::netz::TorPhase::Aus);
}

/// D-34: an old `netz.json` that chose the direct connection (BA-20 switch off, server default
/// off) still connects via Tor, and the file is removed.
#[test]
fn altes_netz_json_mit_direktwahl_geht_ueber_tor() {
    let d = tempfile::tempdir().unwrap();
    let datei = d.path().join("netz.json");
    std::fs::write(&datei, br#"{"tor":false,"server_standard":false}"#).unwrap();
    let k = Klient::neu(
        "https://chat.marlonmagdich.de".into(),
        Some("zq3t42sqseby7yya6yag4jkbx3w2dbkuvlwfxwslgs6tebhsemizvvad.onion".into()),
        d.path().to_string_lossy().to_string(),
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(k.tor_status().phase, klient::netz::TorPhase::Startet);
    assert!(!datei.exists());
}
