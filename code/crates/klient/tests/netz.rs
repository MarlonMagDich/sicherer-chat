//! T06: transport, error mapping, challenge login and relay login against the real server.
mod gemeinsam;

use std::sync::Arc;

use gemeinsam::Testserver;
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
