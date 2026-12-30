//! BA-23/T05: a native app registers its push token (`PUT /api/push`) and can switch it off.
mod gemeinsam;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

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

/// Test server with APNs on, sending to `basis`.
async fn server(basis: String) -> Testserver {
    let doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
        .unwrap();
    let pem = format!(
        "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
        STANDARD.encode(doc.as_ref())
    );
    Testserver::starten_mit(|k| {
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
        k.apns_basis = Some(basis);
    })
    .await
}

/// FE-09: reading a message sends a read receipt; it must not push to the sender, a real
/// message must. The push service here only counts connection attempts.
#[tokio::test(flavor = "multi_thread")]
async fn lesebestaetigung_weckt_nicht_nachricht_schon() {
    let dienst = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let basis = format!("http://{}", dienst.local_addr().unwrap());
    let versuche = Arc::new(AtomicUsize::new(0));
    let z = versuche.clone();
    tokio::spawn(async move {
        while dienst.accept().await.is_ok() {
            z.fetch_add(1, Ordering::SeqCst);
        }
    });
    let s = server(basis).await;
    let anna = s.konto("anna").await;
    let bert = s.konto("bert").await;
    let qr = anna.k.eigener_kontakt_qr().await.unwrap();
    let chat = bert.k.kontakt_qr_scannen(qr, false).await.unwrap().gruppe;
    anna.k.eingang_abholen().await.unwrap();
    anna.k
        .push_setzen("apns".into(), "ab".repeat(32), "standard".into())
        .await
        .unwrap();
    anna.k
        .senden(chat.clone(), "Hallo".into(), false)
        .await
        .unwrap();
    // Registers the wake-up for the chat, then the app is in the background.
    anna.k.synchronisieren().await.unwrap();
    anna.k.clone().hintergrund(20).await;
    tokio::time::sleep(Duration::from_millis(300)).await;

    let eintraege = || -> i64 {
        s.z.db()
            .query_row(
                "SELECT MAX(naechste_seq) FROM gruppen_postfaecher",
                [],
                |r| r.get(0),
            )
            .unwrap()
    };
    bert.k.abholen(chat.clone()).await.unwrap();
    let vorher = eintraege();
    bert.k.ansehen(chat.clone()).await.unwrap();
    for _ in 0..100 {
        if eintraege() > vorher {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(eintraege() > vorher, "the receipt was deposited");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(versuche.load(Ordering::SeqCst), 0, "receipt: no push");

    bert.k.senden(chat, "Antwort".into(), false).await.unwrap();
    for _ in 0..100 {
        if versuche.load(Ordering::SeqCst) > 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let lage: Vec<(i64, bool, u32)> = {
        let db = s.z.db();
        let mut q = db
            .prepare(
                "SELECT a.geraet, EXISTS(SELECT 1 FROM push_wecker w WHERE w.geraet = a.geraet)
                 FROM push_abos a",
            )
            .unwrap();
        q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .map(|(g, w)| (g, w, s.z.push.online_anzahl(g)))
            .collect()
    };
    panic!("a real message must push (device, wake-up registered, sockets): {lage:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn apns_anmelden_und_abmelden() {
    let s = server("http://127.0.0.1:9".into()).await;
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
