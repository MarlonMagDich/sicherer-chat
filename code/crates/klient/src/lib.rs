//! Client core of Sicherer Chat (D-25): store, unlock, account, contacts, pairing over
//! `kern`. Swift and Kotlin call it only through UniFFI (`docs/protokoll.md`, UniFFI boundary);
//! no key, MLS state or raw server response crosses that boundary.

uniffi::setup_scaffolding!();

pub mod abgleich;
pub mod api;
pub mod ausgang;
pub mod beziehung;
pub mod dateien;
pub mod eigeneswelcome;
pub mod einladungslink;
pub mod einmal;
pub mod entsperren;
pub mod fehler;
pub mod fehlversuche;
pub mod fernloeschen;
pub mod geraete;
pub mod geraeteabgleich;
pub mod gruppen;
pub mod kontakte;
pub mod konto;
pub mod kontoaufrufe;
pub mod kontogruppe;
pub mod kopplung;
pub mod lebenszyklus;
pub mod melden;
pub mod mitgliedsstand;
pub mod nachrichten;
pub mod netz;
pub mod notfall;
pub mod passphrase;
pub mod push;
pub mod quittungen;
pub mod relais;
pub mod schluesselwechsel;
pub mod selbstloeschen;
pub mod sitzung;
pub mod sperre;
pub mod stumm;
pub mod tippen;
pub mod torsteuerung;
pub mod tresor;
pub mod woerter;
pub mod zugang;

pub use fehler::{Ergebnis, KlientFehler};

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64};
use std::sync::{Arc, Mutex as StdMutex};

use crate::api::Api;
use crate::entsperren::{Passkeys, Plattformschluessel};
use crate::netz::Transport;
use crate::relais::Relais;
use crate::sperre::{Entsperrt, Sperre};

/// Version of the client core (shown under „Über“).
#[uniffi::export]
pub fn kern_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

/// Async round trip through the tokio runtime (smoke test for the bindings).
#[uniffi::export(async_runtime = "tokio")]
pub async fn bereit() -> bool {
    tokio::task::yield_now().await;
    true
}

/// Events for the UI (implemented in Swift/Kotlin; called from a background thread).
#[uniffi::export(with_foreign)]
pub trait Beobachter: Send + Sync {
    /// The core locked itself (auto-lock) or does so once the outbox is done (lock time
    /// „sofort“, FE-13); show the lock screen.
    fn gesperrt(&self);
    /// Contacts, contact requests or groups changed.
    fn kontakte_geaendert(&self);
    /// A chat changed (new message, delivery state, rule, ended); `gruppe` = chat id.
    fn chat_geaendert(&self, gruppe: String);
    /// The built-in Tor client changed phase or progress (BA-20).
    fn tor_geaendert(&self, status: netz::TorStatus);
    /// Someone started or stopped typing in chat `gruppe` (AE-23); read `tippt_gerade`.
    fn tippen_geaendert(&self, gruppe: String);
}

/// The client core: the only object the apps hold. All methods are safe to call from any
/// thread; account operations run one at a time.
#[derive(uniffi::Object)]
pub struct Klient {
    pub(crate) verzeichnis: PathBuf,
    pub(crate) api: Api,
    pub(crate) relais: Relais,
    pub(crate) zustand: tokio::sync::Mutex<Option<Entsperrt>>,
    pub(crate) sperre: StdMutex<Sperre>,
    pub(crate) plattform: Option<Arc<dyn Plattformschluessel>>,
    pub(crate) passkeys: Option<Arc<dyn Passkeys>>,
    pub(crate) beobachter: Option<Arc<dyn Beobachter>>,
    pub(crate) argon2: (u32, u32),
    pub(crate) kopplung: StdMutex<Option<kopplung::NeueKopplung>>,
    /// Test clock offset (ms), see `nachrichten::Lauf`.
    pub(crate) versatz: AtomicI64,
    /// Background loop while unlocked (relay pushes, sends, self-destruct sweep).
    pub(crate) hintergrund: StdMutex<Option<tokio::task::JoinHandle<()>>>,
    /// Decoy view after the emergency passphrase (`notfall.rs`).
    pub(crate) attrappe: AtomicBool,
    /// App in the foreground (BA-20: relay kept open, Tor active); false after `hintergrund`.
    pub(crate) vorne: AtomicBool,
    /// Running device wipe (`notfall.rs`).
    pub(crate) loeschung: StdMutex<Option<tokio::task::JoinHandle<()>>>,
    /// Weak self reference for tasks that must outlive a call (remote wipe).
    pub(crate) selbst: std::sync::Weak<Klient>,
    /// The Tor transport of `neu` (BA-20, D-34); unset for a local test server and for
    /// `mit_transport` (tests).
    pub(crate) tor: std::sync::OnceLock<Arc<netz::Tor>>,
    /// App Attest / Play Integrity of the app (BA-21), see [`Klient::attestierung_setzen`].
    pub(crate) attestierer: StdMutex<Option<Arc<dyn kopplung::Attestierung>>>,
    /// Tests only: server device key instead of the pinned one (`geraete.rs`).
    pub(crate) test_geraeteschluessel: StdMutex<Option<Vec<u8>>>,
    /// Typing indicator state, memory only (`tippen.rs`, AE-23).
    pub(crate) tippen: StdMutex<tippen::Tippzustand>,
    /// Chats with a background outbox worker running → „run again when done“ (BA-33 R).
    pub(crate) ausgang_laeuft: StdMutex<std::collections::HashMap<String, bool>>,
    /// New chats whose first fetch is still due → fetch running (`quittungen.rs`, BA-41).
    pub(crate) abos: StdMutex<std::collections::HashMap<String, bool>>,
    /// Background work under way and running attachment uploads (`ausgang.rs`, FE-13).
    pub(crate) hintergrundarbeiten: std::sync::atomic::AtomicU32,
    pub(crate) uploads: std::sync::atomic::AtomicU32,
    /// Steps of the background loop under way (server event or sweep, FE-15).
    pub(crate) schritte: std::sync::atomic::AtomicU32,
}

impl Klient {
    pub(crate) fn attestierer(&self) -> Option<Arc<dyn kopplung::Attestierung>> {
        self.attestierer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

pub(crate) fn verbinden<T: Send + 'static>(
    r: Result<Ergebnis<T>, tokio::task::JoinError>,
) -> Ergebnis<T> {
    r.map_err(|_| KlientFehler::intern("join"))?
}

impl Klient {
    /// Core over any transport (tests, Tor in BA-20). `argon2` = (KiB, passes) for new
    /// passphrase wrappers.
    pub fn mit_transport(
        transport: Arc<dyn Transport>,
        verzeichnis: PathBuf,
        plattform: Option<Arc<dyn Plattformschluessel>>,
        passkeys: Option<Arc<dyn Passkeys>>,
        beobachter: Option<Arc<dyn Beobachter>>,
        argon2: (u32, u32),
    ) -> Arc<Self> {
        Arc::new_cyclic(|selbst| Self {
            selbst: selbst.clone(),
            verzeichnis,
            api: Api::neu(transport),
            relais: Relais::default(),
            zustand: tokio::sync::Mutex::new(None),
            sperre: StdMutex::new(Sperre::default()),
            plattform,
            passkeys,
            beobachter,
            argon2,
            kopplung: StdMutex::new(None),
            versatz: AtomicI64::new(0),
            hintergrund: StdMutex::new(None),
            attrappe: AtomicBool::new(false),
            vorne: AtomicBool::new(true),
            loeschung: StdMutex::new(None),
            tor: std::sync::OnceLock::new(),
            attestierer: StdMutex::new(None),
            test_geraeteschluessel: StdMutex::new(None),
            tippen: StdMutex::new(tippen::Tippzustand::default()),
            ausgang_laeuft: StdMutex::new(Default::default()),
            abos: StdMutex::new(Default::default()),
            hintergrundarbeiten: Default::default(),
            uploads: Default::default(),
            schritte: Default::default(),
        })
    }

    pub fn verzeichnis(&self) -> &std::path::Path {
        &self.verzeichnis
    }

    /// The unlocked state, or `Gesperrt`.
    pub(crate) async fn offen(&self) -> Ergebnis<tokio::sync::MappedMutexGuard<'_, Entsperrt>> {
        if self.ist_attrappe() {
            return Err(KlientFehler::netzwerk());
        }
        let g = self.zustand.lock().await;
        if g.as_ref().is_some_and(|e| e.fernloeschen) {
            // Removed with a wipe command (BA-21 T06), seen by an earlier call: wipe now.
            drop(g);
            crate::fernloeschen::ausfuehren(self).await;
            return Err(KlientFehler::gesperrt());
        }
        let mut g = tokio::sync::MutexGuard::try_map(g, Option::as_mut)
            .map_err(|_| KlientFehler::gesperrt())?;
        konto::wiederherstellen(&mut g)?;
        Ok(g)
    }

    /// Unlocked state as it is, without [`konto::wiederherstellen`] (integration tests; panics
    /// when locked).
    #[doc(hidden)]
    pub async fn offen_fuer_tests(&self) -> tokio::sync::MappedMutexGuard<'_, Entsperrt> {
        let g = self.zustand.lock().await;
        tokio::sync::MutexGuard::try_map(g, Option::as_mut)
            .ok()
            .expect("entsperrt")
    }

    #[doc(hidden)]
    pub fn api_fuer_tests(&self) -> &Api {
        &self.api
    }
}
