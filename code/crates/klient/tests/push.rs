//! BA-23/T05: a native app registers its push token (`PUT /api/push`) and can switch it off.
mod gemeinsam;

use std::sync::Arc;

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use gemeinsam::Testserver;
use klient::fehler::KlientFehler;

fn abos(s: &Testserver) -> Vec<(String, String, String)> {
    let db = s.z.db();
    let mut q = db.prepare("SELECT art, ziel, ton FROM push_abos").unwrap();
    q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn apns_anmelden_und_abmelden() {
    let doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
        .unwrap();
    let pem = format!(
        "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
        STANDARD.encode(doc.as_ref())
    );
    let s = Testserver::starten_mit(|k| {
        k.apns = Some(Arc::new(
            server::apns::Zugang::lesen(
                &pem,
                "ABC123DEFG",
                "TEAM123456",
                "de.marlonmagdich.chat",
                true,
            )
            .unwrap(),
        ));
        k.apns_basis = Some("http://127.0.0.1:9".into());
    })
    .await;
    let anna = s.konto("anna").await;
    let token = "ab".repeat(32);

    // Unknown kind or empty token: German input error, nothing stored.
    let f = anna
        .k
        .push_setzen("webpush".into(), token.clone(), "standard".into())
        .await
        .unwrap_err();
    assert!(matches!(f, KlientFehler::Eingabe { .. }), "{f:?}");
    assert!(
        anna.k
            .push_setzen("apns".into(), String::new(), "standard".into())
            .await
            .is_err()
    );
    // Malformed APNs token: the server refuses it.
    assert!(
        anna.k
            .push_setzen("apns".into(), "xyz".into(), "standard".into())
            .await
            .is_err()
    );
    // Unknown sound choice (BA-30): refused locally.
    assert!(
        anna.k
            .push_setzen("apns".into(), token.clone(), "laut".into())
            .await
            .is_err()
    );
    assert!(abos(&s).is_empty());

    anna.k
        .push_setzen("apns".into(), token.clone(), "standard".into())
        .await
        .unwrap();
    assert_eq!(
        abos(&s),
        vec![("apns".to_owned(), token.clone(), "standard".to_owned())]
    );
    // A new token replaces the old one (one subscription per device).
    // The sound choice travels along (APNs alert sound).
    let neu = "cd".repeat(32);
    anna.k
        .push_setzen("apns".into(), neu.clone(), "eigen".into())
        .await
        .unwrap();
    assert_eq!(abos(&s), vec![("apns".to_owned(), neu, "eigen".to_owned())]);

    anna.k.push_aus().await.unwrap();
    assert!(abos(&s).is_empty());
}
