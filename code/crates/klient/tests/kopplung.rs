//! T09: device pairing between an existing and a new device; device list and removal.
mod gemeinsam;

use gemeinsam::{PASSPHRASE, Testserver};
use klient::KlientFehler;

#[tokio::test(flavor = "multi_thread")]
async fn neues_geraet_koppeln_und_entfernen() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let neu = s.geraet();
    let (a, n) = (anna.k.clone(), neu.k.clone());

    let f = a.geraet_koppeln("kein code".into()).await.unwrap_err();
    assert_eq!(f.text(), "Das ist kein Kopplungscode dieser App.");

    let qr = n.kopplung_starten().unwrap();
    assert!(qr.starts_with("SCGERAET1:"));
    let alt = tokio::spawn({
        let a = a.clone();
        async move { a.geraet_koppeln(qr).await }
    });
    assert!(n.kopplung_abwarten().await.unwrap());
    // Weak passphrase is refused before anything happens; the package stays for a retry.
    assert!(matches!(
        n.clone().kopplung_abschliessen("kurz".into()).await,
        Err(KlientFehler::Eingabe { .. })
    ));
    n.clone()
        .kopplung_abschliessen(PASSPHRASE.into())
        .await
        .unwrap();
    assert!(n.ist_offen().await && n.eingerichtet());
    assert_eq!(n.benutzername().await.unwrap(), "anna");
    let gekoppelt = alt.await.unwrap().unwrap();
    assert!(!gekoppelt.dieses);
    neu.schluessel_abwarten().await;

    let ga = a.geraete().await.unwrap();
    let gn = n.geraete().await.unwrap();
    assert_eq!((ga.len(), gn.len()), (2, 2));
    assert_eq!(
        ga.iter().find(|g| !g.dieses).unwrap().geraet,
        gn.iter().find(|g| g.dieses).unwrap().geraet
    );
    assert_eq!(
        gekoppelt.geraet,
        gn.iter().find(|g| g.dieses).unwrap().geraet
    );

    // The new device has its own store and passphrase.
    n.sperren().await;
    n.clone()
        .entsperren_mit_passphrase(PASSPHRASE.into())
        .await
        .unwrap();

    // This device cannot remove itself; the other one is removed and loses access.
    let selbst = ga.iter().find(|g| g.dieses).unwrap().id;
    assert_eq!(
        a.geraet_entfernen(selbst).await.unwrap_err().code(),
        Some("eigenes_geraet")
    );
    a.geraet_entfernen(gekoppelt.id).await.unwrap();
    assert_eq!(a.geraete().await.unwrap().len(), 1);
    n.sperren().await;
    // A background login of `n` (relay reconnect, outbox retry) may already have received the
    // wipe command (BA-21 T06) and wiped the device; otherwise its next login is refused.
    match n.clone().entsperren_mit_passphrase(PASSPHRASE.into()).await {
        Ok(_) => assert!(n.geraete().await.is_err(), "removed device cannot log in"),
        Err(f) => assert!(
            f.text().contains("kein Konto"),
            "only the remote wipe may block unlocking: {f}"
        ),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn abbrechen() {
    let s = Testserver::starten().await;
    let neu = s.geraet();
    let n = neu.k.clone();
    n.kopplung_starten().unwrap();
    n.kopplung_abbrechen();
    assert!(n.kopplung_abwarten().await.is_err());
    assert!(
        n.clone()
            .kopplung_abschliessen(PASSPHRASE.into())
            .await
            .is_err()
    );
    assert!(!n.eingerichtet());
}
