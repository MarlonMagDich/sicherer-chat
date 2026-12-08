//! T10: remaining cases ported from `api.test.ts`, `konto.test.ts`, `kontakte.server.test.ts`,
//! `einladungen.server.test.ts` and `schluesselwechsel.test.ts`.
mod gemeinsam;

use gemeinsam::{PASSPHRASE, Testserver};
use klient::kontakte::{self, Kontaktzustand};
use klient::netz::Methode;

#[tokio::test(flavor = "multi_thread")]
async fn neue_anmeldung_nach_abgelaufener_sitzung() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let k = anna.k.clone();
    // HTTP: an unknown token → `nicht_angemeldet` → one login, then the call succeeds.
    {
        let mut o = k.offen_fuer_tests().await;
        o.server.setzen("abgelaufen".into());
        let v = k
            .api_fuer_tests()
            .mit(&mut o, Methode::Get, "/api/geraete", None)
            .await
            .unwrap();
        assert_eq!(v["geraete"].as_array().unwrap().len(), 1);
        assert_ne!(o.server.token(), Some("abgelaufen"));
    }
    // Relay: `anmelden` with the stale token is refused, the core logs in again.
    let code = k.kontaktcode_erstellen().await.unwrap();
    let bert = s.konto("bert").await;
    bert.k.kontaktcode_einloesen(code).await.unwrap();
    k.offen_fuer_tests()
        .await
        .server
        .setzen("abgelaufen".into());
    assert_eq!(k.eingang_abholen().await.unwrap().len(), 1);
    assert_ne!(
        k.offen_fuer_tests().await.server.token(),
        Some("abgelaufen")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn entsperren_stellt_dieselbe_identitaet_her_und_fuellt_nicht_doppelt() {
    let s = Testserver::starten().await;
    let anna = s.konto("anna").await;
    let k = anna.k.clone();
    let vorher = k.offen_fuer_tests().await.kern.identitaet().unwrap();
    k.sperren().await;
    k.clone()
        .entsperren_mit_passphrase(PASSPHRASE.into())
        .await
        .unwrap();
    anna.schluessel_abwarten().await;
    let mut o = k.offen_fuer_tests().await;
    assert_eq!(o.kern.identitaet().unwrap(), vorher);
    // Full: refill only below 20 or without last resort.
    assert_eq!(
        klient::konto::schluessel_auffuellen(k.api_fuer_tests(), &mut o)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn abgelaufenes_qr_geheimnis_wird_anfrage() {
    let s = Testserver::starten().await;
    let (anna, bert) = (s.konto("anna").await, s.konto("bert").await);
    let qr = anna.k.eigener_kontakt_qr().await.unwrap();
    // The secret is gone on anna's side (expired after 15 min, here: removed).
    anna.k
        .offen_fuer_tests()
        .await
        .tresor
        .entfernen("beziehungen")
        .unwrap();
    bert.k.kontakt_qr_scannen(qr, false).await.unwrap();
    assert!(anna.k.eingang_abholen().await.unwrap().is_empty());
    let anf = anna.k.anfragen().await.unwrap();
    assert_eq!(anf.len(), 1);
    assert_eq!(anf[0].name, "bert");
}

#[tokio::test(flavor = "multi_thread")]
async fn bekanntes_geraet_mit_anderem_schluessel_ist_ein_wechsel() {
    let s = Testserver::starten().await;
    let (anna, bert) = (s.konto("anna").await, s.konto("bert").await);
    let k = bert
        .k
        .kontaktcode_einloesen(anna.k.kontaktcode_erstellen().await.unwrap())
        .await
        .unwrap();
    {
        let o = bert.k.offen_fuer_tests().await;
        let mut c = kontakte::zu_gruppe(&o.tresor, &k.gruppe).unwrap().unwrap();
        c.geraete[0].schluessel = "anders".into();
        kontakte::speichern(&o.tresor, c).unwrap();
    }
    assert_eq!(
        bert.k.schluessel_pruefen().await.unwrap()[0].zustand,
        Kontaktzustand::SchluesselGeaendert
    );
    // Own devices never count; a contact without stored devices learns them without a change.
    {
        let o = bert.k.offen_fuer_tests().await;
        let mut c = kontakte::zu_gruppe(&o.tresor, &k.gruppe).unwrap().unwrap();
        c = kontakte::bestaetigen(c);
        assert!(c.geraete.is_empty());
        kontakte::speichern(&o.tresor, c).unwrap();
    }
    let c = bert.k.schluessel_pruefen().await.unwrap().remove(0);
    assert_eq!((c.zustand, c.geraete), (Kontaktzustand::Unverifiziert, 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn fremde_einladung_kann_nicht_zurueckgezogen_werden() {
    let s = Testserver::starten().await;
    let (anna, bert) = (s.konto("anna").await, s.konto("bert").await);
    let e = anna.k.einladung_erstellen().await.unwrap();
    assert!(bert.k.einladung_zurueckziehen(e.id.clone()).await.is_err());
    assert_eq!(anna.k.einladungen().await.unwrap().einladungen.len(), 1);
}
