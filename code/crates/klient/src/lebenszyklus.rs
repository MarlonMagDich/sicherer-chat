//! Lifecycle of the core (split from `lib.rs`, BA-33 T01): construction over Tor, taking over
//! an unlocked state, locking, background/foreground and push wake-ups (BA-20).

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use crate::ausgang::Ausgangsende;
use crate::entsperren::{Passkeys, Plattformschluessel};
use crate::fehler::Ergebnis;
use crate::netz::{self, Direkt, Transport};
use crate::sperre::{self, Entsperrt, Zeitpunkt};
use crate::{Beobachter, Klient, konto};

impl Klient {
    /// Takes over a freshly opened or created state; background key top-up.
    pub(crate) async fn uebernehmen(self: &Arc<Self>, e: Entsperrt) {
        self.sperre
            .lock()
            .expect("sperre")
            .setzen(e.daten.einstellungen.sperrzeit);
        *self.zustand.lock().await = Some(e);
        let _ = self.vorbereiten().await;
        self.hintergrund_starten();
        self.offene_abonnieren();
        let k = Arc::clone(self);
        tokio::spawn(async move {
            if let Ok(mut e) = k.offen().await {
                let _ = konto::schluessel_auffuellen(&k.api, &mut e).await;
            }
        });
    }

    #[doc(hidden)]
    pub async fn relais_verbunden_fuer_tests(&self) -> bool {
        self.relais.ist_verbunden().await
    }

    pub(crate) fn im_vordergrund(&self) -> bool {
        self.vorne.load(Ordering::SeqCst)
    }

    /// Opens the relay socket if it is closed (pushes need it in the foreground).
    pub(crate) async fn relais_halten(&self) {
        if self.relais.ist_verbunden().await {
            return;
        }
        // BA-33 R4: the slow connect runs without the account lock.
        let _ = self.ohne_sperre_verbinden().await;
        self.relais_im_hintergrund_schliessen().await;
    }

    /// FE-11: a connect that ended after the app went to the background (outbox worker,
    /// `relais_halten`, fetch after a queued event) must not leave the socket open: the server
    /// would count the device as online and send no push.
    pub(crate) async fn relais_im_hintergrund_schliessen(&self) {
        // A running outbox worker closes it when done.
        let ausgang_laeuft = !self
            .ausgang_laeuft
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty();
        if self.im_vordergrund() || ausgang_laeuft || !self.relais.ist_verbunden().await {
            return;
        }
        {
            // Under the account lock: never cuts off a fetch of `geweckt`. Locked: already closed.
            let Ok(_konto) = self.offen().await else {
                return;
            };
            self.relais.trennen().await;
        }
        // Back in the foreground meanwhile: its own connect may just have been closed.
        if self.im_vordergrund() {
            let _ = self.ohne_sperre_verbinden().await;
        }
    }

    pub(crate) fn tor_ruhen(&self, ruhig: bool) {
        if let Some(t) = self.tor.get() {
            t.ruhen(ruhig);
        }
    }
}

#[uniffi::export(async_runtime = "tokio")]
impl Klient {
    /// Core talking through the built-in Tor client to `onion` (`<56>.onion`, BA-20); Tor is
    /// always on (D-34). Without `onion` only a local test server (`localhost`/loopback
    /// `server`) is accepted, so no device ever reaches the real server without Tor. Store in
    /// `verzeichnis` (app sandbox, excluded from backups); an old `netz.json` (switch and
    /// server default of BA-20) is ignored and removed.
    #[uniffi::constructor]
    pub fn neu(
        server: String,
        onion: Option<String>,
        verzeichnis: String,
        plattform: Option<Arc<dyn Plattformschluessel>>,
        passkeys: Option<Arc<dyn Passkeys>>,
        beobachter: Option<Arc<dyn Beobachter>>,
    ) -> Ergebnis<Arc<Self>> {
        let melder: Option<netz::tor::Melder> = beobachter.clone().map(|b| {
            let m: netz::tor::Melder = Arc::new(move |s| b.tor_geaendert(s));
            m
        });
        let ordner = std::path::Path::new(&verzeichnis);
        let _ = std::fs::remove_file(ordner.join("netz.json"));
        let (transport, tor): (Arc<dyn Transport>, _) = match onion {
            Some(o) => {
                let t = Arc::new(netz::Tor::neu(&o, ordner, melder)?);
                (t.clone(), Some(t))
            }
            None => (Arc::new(Direkt::lokal(&server)?), None),
        };
        let k = Self::mit_transport(
            transport,
            verzeichnis.into(),
            plattform,
            passkeys,
            beobachter,
            kern::passwort::STANDARD,
        );
        if let Some(t) = tor {
            let _ = k.tor.set(t);
        }
        Ok(k)
    }

    /// Locks: relay closed, keys wiped, database closed.
    pub async fn sperren(&self) {
        self.attrappe
            .store(false, std::sync::atomic::Ordering::Relaxed);
        self.hintergrund_beenden();
        // Whoever holds the account or the relay while the network hangs gives it back now.
        self.api.anhalten(true);
        self.relais.trennen().await;
        *self.kopplung.lock().expect("kopplung") = None;
        self.tippen
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .leeren();
        sperre::sperren(&mut *self.zustand.lock().await);
        // After closing the account: a connect that still got a token is void as well.
        self.relais.sperren().await;
        self.api.anhalten(false);
    }

    /// The app went to the background: sends what is queued for at most `hoechstens_s` seconds
    /// (FE-13, the platform keeps the process alive that long), then closes the relay and lets
    /// Tor rest (BA-20: the OS suspends the app soon). Locks after the chosen time; „sofort“:
    /// as soon as the outbox is done, the lock screen comes at once. Runs to its end even if the
    /// caller goes away.
    pub async fn hintergrund(self: Arc<Self>, hoechstens_s: u32) -> Ausgangsende {
        let (g, d) = self
            .sperre
            .lock()
            .expect("sperre")
            .hintergrund(Zeitpunkt::jetzt());
        self.vorne.store(false, Ordering::SeqCst);
        if !d.is_zero() {
            let k = Arc::clone(&self);
            tokio::spawn(async move {
                tokio::time::sleep(d).await;
                if k.sperre
                    .lock()
                    .expect("sperre")
                    .faellig(g, Zeitpunkt::jetzt())
                    && k.ist_offen().await
                {
                    k.sperren().await;
                    if let Some(b) = &k.beobachter {
                        b.gesperrt();
                    }
                }
            });
        }
        let frist = Duration::from_secs(hoechstens_s.into());
        tokio::spawn(async move { self.hintergrund_abschliessen(g, d.is_zero(), frist).await })
            .await
            .unwrap_or(Ausgangsende::Fertig)
    }

    /// The app is in the foreground again; true if it is locked now (show the lock screen).
    /// Unlocked: Tor wakes up and the relay reconnects at once.
    pub async fn vordergrund(&self) -> bool {
        let faellig = self
            .sperre
            .lock()
            .expect("sperre")
            .vordergrund(Zeitpunkt::jetzt());
        if faellig {
            self.sperren().await;
        }
        self.vorne.store(true, Ordering::SeqCst);
        self.api.anhalten(false);
        self.tor_ruhen(false);
        let gesperrt = !self.ist_offen().await;
        if !gesperrt && let Some(k) = self.selbst.upgrade() {
            self.offene_abonnieren();
            tokio::spawn(async move { k.relais_halten().await });
        }
        gesperrt
    }

    /// A push woke the app in the background (BA-20): Tor wakes up, the device fetches over
    /// the current path (Tor when on – never direct without the user's choice), then Tor goes
    /// dormant again unless the app came to the foreground meanwhile. Locked: nothing to do
    /// (the store is closed); the app shows a generic notification.
    ///
    /// Returns whether a notification is due (BA-30, R-33): locked → `true` (unknown), else
    /// only when a message from someone else arrived in a chat that is not muted.
    pub async fn geweckt(&self) -> Ergebnis<bool> {
        if !self.ist_offen().await {
            return Ok(true);
        }
        let arbeit = self.hintergrundarbeit();
        let r = self.synchronisieren_mit_eingang().await;
        self.vermerk_auffrischen().await;
        self.schritte_abwarten().await;
        drop(arbeit);
        self.ruhen(false).await;
        r.map(|neu| !neu.is_empty())
    }
}

impl Klient {
    /// Server events that came in during the fetch are handled over its socket, at most 5 s.
    /// Otherwise the background loop would open a new one right after [`Klient::ruhen`] and the
    /// server would count the device as online (FE-15).
    async fn schritte_abwarten(&self) {
        let _ = tokio::time::timeout(Duration::from_secs(5), async {
            while self.schritte.load(Ordering::SeqCst) > 0 || self.relais.ereignisse_warten() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
    }
}
