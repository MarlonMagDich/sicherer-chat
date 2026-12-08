//! Client core of Sicherer Chat (D-25): store, unlock, account, contacts, pairing over
//! `kern`. Swift and Kotlin call it only through UniFFI (`docs/protokoll.md`, UniFFI boundary);
//! no key, MLS state or raw server response crosses that boundary.

uniffi::setup_scaffolding!();

pub mod abgleich;
pub mod api;
pub mod beziehung;
pub mod dateien;
pub mod eigeneswelcome;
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
pub mod kontogruppe;
pub mod kopplung;
pub mod melden;
pub mod nachrichten;
pub mod netz;
pub mod notfall;
pub mod passphrase;
pub mod push;
pub mod relais;
pub mod schluesselwechsel;
pub mod selbstloeschen;
pub mod sitzung;
pub mod sperre;
pub mod tresor;
pub mod woerter;

pub use fehler::{Ergebnis, KlientFehler};

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};

use zeroize::Zeroizing;

use crate::api::Api;
use crate::entsperren::{Entsperrweg, Huellen, Passkeys, Plattformschluessel};
use crate::konto::{Einladung, Einladungen, Einstellungen};
use crate::netz::{Direkt, Transport};
use crate::relais::Relais;
use crate::sperre::{Entsperrt, Sperre, Zeitpunkt};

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
    /// The core locked itself (auto-lock); show the lock screen.
    fn gesperrt(&self);
    /// Contacts, contact requests or groups changed.
    fn kontakte_geaendert(&self);
    /// A chat changed (new message, delivery state, rule, ended); `gruppe` = chat id.
    fn chat_geaendert(&self, gruppe: String);
    /// The built-in Tor client changed phase or progress (BA-20).
    fn tor_geaendert(&self, status: netz::TorStatus);
}

/// The client core: the only object the apps hold. All methods are safe to call from any
/// thread; account operations run one at a time.
#[derive(uniffi::Object)]
pub struct Klient {
    verzeichnis: PathBuf,
    pub(crate) api: Api,
    pub(crate) relais: Relais,
    pub(crate) zustand: tokio::sync::Mutex<Option<Entsperrt>>,
    sperre: StdMutex<Sperre>,
    plattform: Option<Arc<dyn Plattformschluessel>>,
    passkeys: Option<Arc<dyn Passkeys>>,
    pub(crate) beobachter: Option<Arc<dyn Beobachter>>,
    argon2: (u32, u32),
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
    /// Transport choice Tor/direct of `neu` (BA-20); unset for `mit_transport` (tests).
    pub(crate) wahl: std::sync::OnceLock<Arc<netz::Wahl>>,
    /// App Attest / Play Integrity of the app (BA-21), see [`Klient::attestierung_setzen`].
    attestierer: StdMutex<Option<Arc<dyn kopplung::Attestierung>>>,
    /// Tests only: server device key instead of the pinned one (`geraete.rs`).
    pub(crate) test_geraeteschluessel: StdMutex<Option<Vec<u8>>>,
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
            wahl: std::sync::OnceLock::new(),
            attestierer: StdMutex::new(None),
            test_geraeteschluessel: StdMutex::new(None),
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
        tokio::sync::MutexGuard::try_map(g, Option::as_mut).map_err(|_| KlientFehler::gesperrt())
    }

    /// Unlocked state (integration tests; panics when locked).
    #[doc(hidden)]
    pub async fn offen_fuer_tests(&self) -> tokio::sync::MappedMutexGuard<'_, Entsperrt> {
        self.offen().await.expect("entsperrt")
    }

    #[doc(hidden)]
    pub fn api_fuer_tests(&self) -> &Api {
        &self.api
    }

    fn huellen(&self) -> Ergebnis<Huellen> {
        let h = Huellen::laden(&self.verzeichnis)?.ok_or_else(|| {
            KlientFehler::entsperren("Auf diesem Gerät ist kein Konto eingerichtet.")
        })?;
        Ok(h.mit_argon2(self.argon2.0, self.argon2.1))
    }

    /// Takes over a freshly opened or created state; background key top-up.
    pub(crate) async fn uebernehmen(self: &Arc<Self>, e: Entsperrt) {
        self.sperre
            .lock()
            .expect("sperre")
            .setzen(e.daten.einstellungen.sperrzeit);
        *self.zustand.lock().await = Some(e);
        let _ = self.vorbereiten().await;
        self.hintergrund_starten();
        let k = Arc::clone(self);
        tokio::spawn(async move {
            if let Ok(mut e) = k.offen().await {
                let _ = konto::schluessel_auffuellen(&k.api, &mut e).await;
            }
            k.app_konfig_abgleichen().await;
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
        if let Ok(mut e) = self.offen().await {
            let _ = self.relais.sicherstellen(&self.api, &mut e).await;
        }
    }

    fn tor_ruhen(&self, ruhig: bool) {
        if let Some(t) = self.wahl.get().and_then(|w| w.tor()) {
            t.ruhen(ruhig);
        }
    }

    /// Reads `GET /api/app` over the current path and keeps the server's Tor default for the
    /// next start (BA-20 rollback flag; the user's own choice always wins).
    pub(crate) async fn app_konfig_abgleichen(&self) {
        let Some(w) = self.wahl.get() else { return };
        if let Ok(v) = self
            .api
            .roh(netz::Methode::Get, "/api/app", None, None)
            .await
            && let Some(an) = v["tor_standard"].as_bool()
        {
            let _ = w.server_standard_setzen(an);
        }
    }

    async fn entsperrt_mit(
        self: &Arc<Self>,
        s: Ergebnis<tresor::Speicherschluessel>,
    ) -> Ergebnis<()> {
        let s = s?;
        let v = self.verzeichnis.clone();
        let e = verbinden(tokio::task::spawn_blocking(move || konto::oeffnen(&v, s)).await)?;
        self.uebernehmen(e).await;
        Ok(())
    }

    fn plattform(&self) -> Ergebnis<Arc<dyn Plattformschluessel>> {
        self.plattform.clone().ok_or_else(|| {
            KlientFehler::entsperren("Entsperren mit diesem Gerät ist hier nicht verfügbar.")
        })
    }

    fn passkeys(&self) -> Ergebnis<Arc<dyn Passkeys>> {
        self.passkeys.clone().ok_or_else(|| {
            KlientFehler::entsperren("Sicherheitsschlüssel sind hier nicht verfügbar.")
        })
    }
}

#[uniffi::export(async_runtime = "tokio")]
impl Klient {
    /// Core talking to `server` (e.g. `https://chat.marlonmagdich.de`), or through the built-in
    /// Tor client to `onion` (`<56>.onion`, BA-20) when given; store in `verzeichnis` (app
    /// sandbox, excluded from backups).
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
        let tor = match onion {
            Some(o) => Some(Arc::new(netz::Tor::neu(
                &o,
                std::path::Path::new(&verzeichnis),
                melder,
            )?)),
            None => None,
        };
        let wahl = Arc::new(netz::Wahl::neu(
            Direkt::neu(&server)?,
            tor,
            std::path::Path::new(&verzeichnis),
        ));
        let k = Self::mit_transport(
            wahl.clone(),
            verzeichnis.into(),
            plattform,
            passkeys,
            beobachter,
            kern::passwort::STANDARD,
        );
        let _ = k.wahl.set(wahl);
        Ok(k)
    }

    /// State of the built-in Tor client (`Aus` when requests go direct); changes also arrive
    /// via `Beobachter::tor_geaendert`.
    pub fn tor_status(&self) -> netz::TorStatus {
        self.wahl
            .get()
            .and_then(|w| w.tor_aktiv())
            .map_or_else(netz::TorStatus::aus, |t| t.status())
    }

    /// Starts Tor now (app start) instead of on the first request (bootstrap runs on).
    pub async fn tor_starten(&self) -> Ergebnis<()> {
        if let Some(t) = self.wahl.get().and_then(|w| w.tor_aktiv()) {
            t.starten().await?;
        }
        Ok(())
    }

    /// Setting „Über Tor verbinden“ (default on; `false` without an onion address).
    pub fn tor_einstellung(&self) -> bool {
        self.wahl
            .get()
            .is_some_and(|w| w.tor().is_some() && w.netzwahl().tor_an())
    }

    /// Changes „Über Tor verbinden“ (stored per device). The relay reconnects over the new
    /// path; nothing goes direct until the user switched Tor off here.
    pub async fn tor_einstellen(&self, an: bool) -> Ergebnis<()> {
        let w = self
            .wahl
            .get()
            .ok_or_else(|| KlientFehler::intern("wahl"))?;
        if an && w.tor().is_none() {
            return Err(KlientFehler::eingabe(
                "Tor ist in dieser App nicht verfügbar.",
            ));
        }
        w.tor_einstellen(an)?;
        self.relais.trennen().await;
        if let Some(t) = &self.beobachter {
            t.tor_geaendert(self.tor_status());
        }
        Ok(())
    }

    /// After a Tor failure the user confirmed „Ohne Tor verbinden“: direct connection until the
    /// app restarts or Tor is switched on again. Only call after an explicit confirmation
    /// (D-26: never a silent fallback).
    pub async fn ohne_tor_verbinden(&self) {
        if let Some(w) = self.wahl.get() {
            w.ohne_tor_bestaetigt();
            self.relais.trennen().await;
            if let Some(t) = &self.beobachter {
                t.tor_geaendert(self.tor_status());
            }
        }
    }

    /// Whether this device holds an account.
    pub fn eingerichtet(&self) -> bool {
        tresor::vorhanden(&self.verzeichnis) && entsperren::pfad(&self.verzeichnis).exists()
    }

    /// Whether the core is unlocked.
    pub async fn ist_offen(&self) -> bool {
        self.ist_attrappe() || self.zustand.lock().await.is_some()
    }

    pub async fn benutzername(&self) -> Ergebnis<String> {
        Ok(self.offen().await?.daten.name.clone())
    }

    /// Whether `name` is still free (needs a valid invite in invite mode).
    pub async fn name_frei(&self, name: String, einladung: String) -> Ergebnis<bool> {
        self.api.name_frei(&name, einladung.trim()).await
    }

    /// Creates the account with `einladung` and sets up the store with `passphrase`; unlocked
    /// afterwards.
    pub async fn registrieren(
        self: Arc<Self>,
        name: String,
        einladung: String,
        passphrase: String,
    ) -> Ergebnis<()> {
        let passphrase = Zeroizing::new(passphrase);
        self.sperren().await;
        let e = konto::registrieren(
            &self.api,
            &self.verzeichnis,
            &name,
            &einladung,
            &passphrase,
            self.argon2,
            self.attestierer(),
        )
        .await?;
        self.uebernehmen(e).await;
        Ok(())
    }

    /// Sets the platform attestation (App Attest / Play Integrity, D-27) used by registration
    /// and pairing. Without it the server refuses new devices.
    pub fn attestierung_setzen(&self, a: Arc<dyn kopplung::Attestierung>) {
        *self.attestierer.lock().unwrap_or_else(|e| e.into_inner()) = Some(a);
    }

    pub async fn entsperren_mit_passphrase(self: Arc<Self>, passphrase: String) -> Ergebnis<()> {
        if self.ist_offen().await {
            return Ok(());
        }
        self.versuch_erlaubt()?;
        let passphrase = Zeroizing::new(passphrase);
        let h = self.huellen()?;
        let r = verbinden(
            tokio::task::spawn_blocking(move || h.mit_passphrase_oder_notfall(&passphrase)).await,
        );
        match r {
            Ok((s, true)) => {
                self.notfall_ausloesen(s).await;
                Ok(())
            }
            Ok((s, false)) => {
                self.fehlversuche_zuruecksetzen();
                self.entsperrt_mit(Ok(s)).await
            }
            Err(f @ KlientFehler::Entsperren { .. }) => Err(self.fehlversuch(f)),
            Err(f) => Err(f),
        }
    }

    /// Unlock with the device key (biometric prompt on the platform side).
    pub async fn entsperren_mit_geraet(self: Arc<Self>) -> Ergebnis<()> {
        if self.ist_offen().await {
            return Ok(());
        }
        let (h, p) = (self.huellen()?, self.plattform()?);
        let s = verbinden(tokio::task::spawn_blocking(move || h.mit_plattform(p.as_ref())).await);
        self.entsperrt_mit(s).await
    }

    /// Unlock with a passkey or security key (PRF).
    pub async fn entsperren_mit_passkey(self: Arc<Self>) -> Ergebnis<()> {
        if self.ist_offen().await {
            return Ok(());
        }
        let (h, p) = (self.huellen()?, self.passkeys()?);
        let s = verbinden(tokio::task::spawn_blocking(move || h.mit_passkey(p.as_ref())).await);
        self.entsperrt_mit(s).await
    }

    /// Locks: relay closed, keys wiped, database closed.
    pub async fn sperren(&self) {
        self.attrappe
            .store(false, std::sync::atomic::Ordering::Relaxed);
        self.hintergrund_beenden();
        self.relais.trennen().await;
        *self.kopplung.lock().expect("kopplung") = None;
        sperre::sperren(&mut *self.zustand.lock().await);
    }

    /// The app went to the background; locks after the chosen time (at once for „sofort“).
    pub async fn hintergrund(self: Arc<Self>) {
        let (g, d) = self
            .sperre
            .lock()
            .expect("sperre")
            .hintergrund(Zeitpunkt::jetzt());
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
        if d.is_zero() {
            self.sperren().await;
        }
        // BA-20: the OS suspends the app soon; close the relay (it would die silently, a dead
        // Tor circuit even without a close) and let Arti go dormant. Pushes wake the app
        // (`geweckt`), the foreground reconnects (`vordergrund`).
        self.vorne.store(false, Ordering::SeqCst);
        self.relais.trennen().await;
        self.tor_ruhen(true);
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
        self.tor_ruhen(false);
        let gesperrt = !self.ist_offen().await;
        if !gesperrt && let Some(k) = self.selbst.upgrade() {
            tokio::spawn(async move { k.relais_halten().await });
        }
        gesperrt
    }

    /// A push woke the app in the background (BA-20): Tor wakes up, the device fetches over
    /// the current path (Tor when on – never direct without the user's choice), then Tor goes
    /// dormant again unless the app came to the foreground meanwhile. Locked: nothing to do
    /// (the store is closed); the app shows a generic notification.
    pub async fn geweckt(&self) -> Ergebnis<()> {
        if !self.ist_offen().await {
            return Ok(());
        }
        self.tor_ruhen(false);
        let r = self.synchronisieren().await;
        if !self.im_vordergrund() {
            self.relais.trennen().await;
            self.tor_ruhen(true);
        }
        r
    }

    pub async fn einstellungen(&self) -> Ergebnis<Einstellungen> {
        Ok(self.offen().await?.daten.einstellungen.clone())
    }

    pub async fn einstellungen_setzen(&self, e: Einstellungen) -> Ergebnis<()> {
        let mut o = self.offen().await?;
        o.daten.einstellungen = e.clone();
        konto::speichern(&mut o)?;
        self.sperre.lock().expect("sperre").setzen(e.sperrzeit);
        Ok(())
    }

    /// Unlock factors of this device (also while locked).
    pub fn entsperrwege(&self) -> Ergebnis<Vec<Entsperrweg>> {
        Ok(Huellen::laden(&self.verzeichnis)?
            .map(|h| h.wege())
            .unwrap_or_default())
    }

    /// Adds (or renews) unlocking with the device key.
    pub async fn geraet_einrichten(&self) -> Ergebnis<()> {
        let o = self.offen().await?;
        let (mut h, p, s) = (self.huellen()?, self.plattform()?, o.schluessel.clone());
        verbinden(tokio::task::spawn_blocking(move || h.plattform_setzen(&s, p.as_ref())).await)
    }

    /// Adds a passkey or security key named `name`; returns the new factor's id.
    pub async fn passkey_hinzufuegen(&self, name: String) -> Ergebnis<String> {
        let o = self.offen().await?;
        let (mut h, p, s) = (self.huellen()?, self.passkeys()?, o.schluessel.clone());
        verbinden(
            tokio::task::spawn_blocking(move || h.passkey_hinzufuegen(&s, p.as_ref(), &name)).await,
        )
    }

    /// Removes an unlock factor (not the passphrase).
    pub async fn entsperrweg_entfernen(&self, id: String) -> Ergebnis<()> {
        let _o = self.offen().await?;
        self.huellen()?.entfernen(&id, self.plattform.as_deref())
    }

    /// Changes the passphrase after checking the old one.
    pub async fn passphrase_aendern(&self, alt: String, neu: String) -> Ergebnis<()> {
        let (alt, neu) = (Zeroizing::new(alt), Zeroizing::new(neu));
        crate::passphrase::pruefen(&neu)?;
        let o = self.offen().await?;
        let (mut h, s) = (self.huellen()?, o.schluessel.clone());
        verbinden(
            tokio::task::spawn_blocking(move || {
                h.mit_passphrase(&alt)?;
                if h.ist_notfall(&neu) {
                    return Err(KlientFehler::eingabe(
                        "Die Passphrase muss sich von der Notfall-Passphrase unterscheiden.",
                    ));
                }
                h.passphrase_setzen(&s, &neu)
            })
            .await,
        )
    }

    /// Deletes the account on the server, then everything on this device.
    pub async fn konto_loeschen(&self) -> Ergebnis<()> {
        {
            let mut o = self.offen().await?;
            konto::loeschen(&self.api, &mut o).await?;
        }
        self.sperren().await;
        konto::lokal_loeschen(&self.verzeichnis, self.plattform.as_ref())
    }

    pub async fn einladung_erstellen(&self) -> Ergebnis<Einladung> {
        let mut o = self.offen().await?;
        konto::einladung_erstellen(&self.api, &mut o).await
    }

    pub async fn einladungen(&self) -> Ergebnis<Einladungen> {
        let mut o = self.offen().await?;
        konto::einladungen(&self.api, &mut o).await
    }

    pub async fn einladung_zurueckziehen(&self, id: String) -> Ergebnis<()> {
        let mut o = self.offen().await?;
        konto::einladung_zurueckziehen(&self.api, &mut o, &id).await
    }
}
