//! In-process chat server for the klient integration tests (real HTTP and WebSocket on
//! 127.0.0.1, in-memory database).
#![allow(dead_code)]

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use server::{Konfig, SystemUhr, Zustand};

pub struct Testserver {
    pub basis: String,
    pub z: Zustand,
    _verzeichnis: tempfile::TempDir,
}

impl Testserver {
    pub async fn starten() -> Self {
        Self::starten_mit(|_| {}).await
    }

    /// Server with an adjusted configuration (attestation, device key; BA-21).
    pub async fn starten_mit(anpassen: impl FnOnce(&mut Konfig)) -> Self {
        let verzeichnis = tempfile::tempdir().unwrap();
        let mut konfig = Konfig {
            daten: verzeichnis.path().join("daten"),
            // The free-space guard (default 1 GiB) would make the tests depend on the host's
            // temp file system: below it every deposit fails with `speicher_voll`, which
            // `senden` swallows (the message stays queued) – flaky failures far from the cause.
            min_frei: 0,
            ..Konfig::default()
        };
        anpassen(&mut konfig);
        let z = Zustand::oeffnen(konfig, Arc::new(SystemUhr)).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = server::app(z.clone()).into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self {
            basis: format!("http://127.0.0.1:{port}"),
            z,
            _verzeichnis: verzeichnis,
        }
    }

    /// Also serves the onion path (`CHAT_ONION_ADRESSE`, BA-20) on `adresse`, where a local
    /// tor's `HiddenServicePort 80` points.
    pub async fn onion_lauschen(&self, adresse: &str) {
        let listener = tokio::net::TcpListener::bind(adresse).await.unwrap();
        let app = server::app(self.z.clone())
            .layer(axum::Extension(server::begrenzung::Onion))
            .into_make_service();
        tokio::spawn(async move { axum::serve(listener, app).await });
    }

    /// Operator invite (as `server einladung anlegen`).
    pub fn einladung(&self) -> String {
        server::einladungen::einladung_anlegen(&self.z.db(), None, self.z.jetzt()).unwrap()
    }
}

use klient::entsperren::attrappen;
use klient::fehler::KlientFehler;
use klient::netz::{Anfrage, Antwort, Direkt, Kanal, Transport, Zukunft};
use klient::{Beobachter, Klient};

pub const PASSPHRASE: &str = "Adler Brot Kerze Fluss Tanne Mond";

/// A device: its own store directory, platform key and passkeys, fast Argon2 parameters.
pub struct Geraet {
    pub k: Arc<Klient>,
    pub plattform: Arc<attrappen::Plattform>,
    pub passkeys: Arc<attrappen::Passkeys>,
    pub verzeichnis: tempfile::TempDir,
}

impl Testserver {
    pub fn geraet(&self) -> Geraet {
        let g = self.geraet_ohne_attestierung();
        g.k.attestierung_setzen(Arc::new(TestAttestierung));
        g
    }

    /// A device whose app has no platform attestation (manipulated client, BA-21).
    pub fn geraet_ohne_attestierung(&self) -> Geraet {
        self.geraet_mit(Arc::new(Direkt::neu(&self.basis).unwrap()), None)
    }

    /// A device with its own transport and observer.
    fn geraet_mit(&self, t: Arc<dyn Transport>, b: Option<Arc<dyn Beobachter>>) -> Geraet {
        let verzeichnis = tempfile::tempdir().unwrap();
        let plattform = attrappen::Plattform::neu();
        let passkeys = attrappen::Passkeys::neu();
        let k = Klient::mit_transport(
            t,
            verzeichnis.path().to_owned(),
            Some(plattform.clone()),
            Some(passkeys.clone()),
            b,
            (
                kern::passwort::MIN_SPEICHER_KIB,
                kern::passwort::MIN_DURCHLAEUFE,
            ),
        );
        Geraet {
            k,
            plattform,
            passkeys,
            verzeichnis,
        }
    }

    /// Registered and unlocked device of account `name`.
    pub async fn konto(&self, name: &str) -> Geraet {
        self.anmelden(self.geraet(), name).await
    }

    /// Like [`Self::konto`], with recorded UI events and outgoing requests.
    pub async fn konto_beobachtet(&self, name: &str) -> (Geraet, Arc<Ereignisse>, Arc<Mitschnitt>) {
        let e = Arc::new(Ereignisse::default());
        let m = Arc::new(Mitschnitt {
            innen: Direkt::neu(&self.basis).unwrap(),
            offline: Default::default(),
            gesendet: Default::default(),
            kanal_anhalten: Default::default(),
            kanal_wartet: Default::default(),
            upload_anhalten: Default::default(),
        });
        let g = self.geraet_mit(m.clone(), Some(e.clone()));
        g.k.attestierung_setzen(Arc::new(TestAttestierung));
        (self.anmelden(g, name).await, e, m)
    }

    async fn anmelden(&self, g: Geraet, name: &str) -> Geraet {
        g.k.clone()
            .registrieren(name.into(), self.einladung(), PASSPHRASE.into())
            .await
            .unwrap();
        g.schluessel_abwarten().await;
        g
    }
}

impl Geraet {
    /// Waits until the background top-up put the key packages and the last resort online.
    pub async fn schluessel_abwarten(&self) {
        for _ in 0..100 {
            let v = {
                let mut o = self.k.offen_fuer_tests().await;
                let api = self.k.api_fuer_tests();
                api.mit(
                    &mut o,
                    klient::netz::Methode::Get,
                    "/api/schluesselpakete",
                    None,
                )
                .await
                .unwrap()
            };
            // Pairing adds the device to the chats at once, which consumes some of them.
            if v["schluesselpakete"].as_u64().is_some_and(|n| n >= 90) && v["reserve"] == true {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("key packages not uploaded");
    }
}

impl Testserver {
    /// Pairs a new device to the account of `alt`; returns it after the chats were extended.
    pub async fn koppeln(&self, alt: &Arc<Klient>) -> Geraet {
        let neu = self.geraet();
        let qr = neu.k.kopplung_starten().unwrap();
        let a = tokio::spawn({
            let alt = alt.clone();
            async move { alt.geraet_koppeln(qr).await }
        });
        assert!(neu.k.kopplung_abwarten().await.unwrap());
        neu.k
            .clone()
            .kopplung_abschliessen(PASSPHRASE.into())
            .await
            .unwrap();
        a.await.unwrap().unwrap();
        neu
    }
}

/// App side of the test attestation (BA-21): `art` „test“ over the client data hash.
pub struct TestAttestierung;

impl klient::kopplung::Attestierung for TestAttestierung {
    fn attestieren(
        &self,
        client_daten_hash: Vec<u8>,
    ) -> Result<klient::kopplung::AttestNachweis, klient::entsperren::PlattformFehler> {
        Ok(klient::kopplung::AttestNachweis {
            art: "test".into(),
            daten: klient::api::b64(&client_daten_hash),
            warnung: false,
        })
    }
}

/// Server side: accepts only `test` attestations over exactly the signed message.
#[derive(Debug)]
pub struct TestPruefer;

impl server::attest::Pruefer for TestPruefer {
    fn pruefen<'a>(
        &'a self,
        n: &'a server::attest::Nachweis,
        nachricht: [u8; 32],
        _: u64,
    ) -> server::attest::Zukunft<'a> {
        Box::pin(async move {
            if n.art == "test" && n.daten == server::b64(&nachricht) {
                Ok(if n.warnung {
                    server::attest::Stufe::Warnung
                } else {
                    server::attest::Stufe::Geprueft
                })
            } else {
                Err("test")
            }
        })
    }
}

/// Server with enforced attestation and device key `geheim` (BA-21).
pub fn mit_attestierung(geheim: [u8; 64]) -> impl FnOnce(&mut Konfig) {
    move |k| {
        k.attestierung = true;
        k.pruefer = Arc::new(TestPruefer);
        k.geraeteschluessel = Some(Arc::new(
            server::bestaetigung::Schluessel::aus_geheimnis(&geheim).unwrap(),
        ));
    }
}

/// Records the UI events per chat.
#[derive(Default)]
pub struct Ereignisse {
    pub chats: Mutex<Vec<String>>,
    pub tippen: Mutex<Vec<String>>,
    pub gesperrt: std::sync::atomic::AtomicU32,
}

impl Beobachter for Ereignisse {
    fn gesperrt(&self) {
        self.gesperrt.fetch_add(1, Ordering::SeqCst);
    }
    fn kontakte_geaendert(&self) {}
    fn chat_geaendert(&self, gruppe: String) {
        self.chats.lock().unwrap().push(gruppe);
    }
    fn tor_geaendert(&self, _: klient::netz::TorStatus) {}
    fn tippen_geaendert(&self, gruppe: String) {
        self.tippen.lock().unwrap().push(gruppe);
    }
}

/// Transport that records everything the client hands to the network (before TLS: HTTP path and
/// body, relay frames) and can be cut off.
pub struct Mitschnitt {
    innen: Direkt,
    pub offline: Arc<AtomicBool>,
    pub gesendet: Arc<Mutex<Vec<String>>>,
    /// Holds new relay sockets back (`kanal_wartet` tells that one is held).
    pub kanal_anhalten: AtomicBool,
    pub kanal_wartet: AtomicBool,
    /// Holds attachment uploads back (FE-13).
    pub upload_anhalten: AtomicBool,
}

struct MitschnittKanal {
    innen: Box<dyn Kanal>,
    offline: Arc<AtomicBool>,
    gesendet: Arc<Mutex<Vec<String>>>,
}

impl Transport for Mitschnitt {
    fn senden(&self, a: Anfrage) -> Zukunft<'_, Result<Antwort, KlientFehler>> {
        if self.offline.load(Ordering::SeqCst) {
            return Box::pin(async { Err(KlientFehler::netzwerk()) });
        }
        let koerper = a.koerper.as_ref().map(|(k, _)| k.as_slice()).unwrap_or(&[]);
        self.gesendet.lock().unwrap().push(format!(
            "{} {}",
            a.pfad,
            String::from_utf8_lossy(koerper)
        ));
        Box::pin(async move {
            while a.pfad.starts_with("/api/dateien?") && self.upload_anhalten.load(Ordering::SeqCst)
            {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            self.innen.senden(a).await
        })
    }

    fn kanal(&self, pfad: &str) -> Zukunft<'_, Result<Box<dyn Kanal>, KlientFehler>> {
        let pfad = pfad.to_owned();
        Box::pin(async move {
            if self.offline.load(Ordering::SeqCst) {
                return Err(KlientFehler::netzwerk());
            }
            let innen = self.innen.kanal(&pfad).await?;
            while self.kanal_anhalten.load(Ordering::SeqCst) {
                self.kanal_wartet.store(true, Ordering::SeqCst);
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            Ok(Box::new(MitschnittKanal {
                innen,
                offline: self.offline.clone(),
                gesendet: self.gesendet.clone(),
            }) as Box<dyn Kanal>)
        })
    }
}

impl Kanal for MitschnittKanal {
    fn senden(&mut self, text: String) -> Zukunft<'_, Result<(), KlientFehler>> {
        if self.offline.load(Ordering::SeqCst) {
            return Box::pin(async { Err(KlientFehler::netzwerk()) });
        }
        self.gesendet.lock().unwrap().push(text.clone());
        self.innen.senden(text)
    }
    fn empfangen(&mut self) -> Zukunft<'_, Option<String>> {
        self.innen.empfangen()
    }
    fn pingen(&mut self) -> Zukunft<'_, Result<(), KlientFehler>> {
        self.innen.pingen()
    }
    fn still_seit(&self) -> std::time::Duration {
        self.innen.still_seit()
    }
}
