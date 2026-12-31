//! Sicherer Chat server: key directory, MLS delivery service (mailbox relay with per-group
//! commit ordering) and blob store. Knows only usernames, device credentials, key packages and
//! opaque padded ciphertext (BA-04).

pub mod ablauf;
pub mod apns;
pub mod attest;
pub mod befehle;
pub mod begrenzung;
pub mod bestaetigung;
pub mod cli;
pub mod dateien;
pub mod db;
pub mod einladungen;
pub mod fcm;
pub mod fehler;
pub mod geraete;
pub mod herausforderung;
pub mod kontingent;
pub mod konto;
pub mod kopplung;
pub mod meldungen;
pub mod ordnung;
pub mod postfaecher;
pub mod push;
pub mod relais;
pub mod sitzung;
pub mod statisch;
pub mod verzeichnis;
pub mod webpush;

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::Duration;

use axum::extract::{FromRequest, FromRequestParts, Path as PfadTeil, Query, Request, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::{Json, Router, routing::get};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rusqlite::Connection;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub use ablauf::{SystemUhr, TestUhr, Uhr};
pub use fehler::Fehler;

/// Registration mode (D-01): invite only, or open to everyone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Registrierung {
    Einladung,
    Offen,
}

impl Registrierung {
    pub fn lesen(wert: &str) -> Option<Self> {
        match wert {
            "einladung" => Some(Self::Einladung),
            "offen" => Some(Self::Offen),
            _ => None,
        }
    }

    pub fn als_text(self) -> &'static str {
        match self {
            Self::Einladung => "einladung",
            Self::Offen => "offen",
        }
    }
}

/// Runtime configuration (environment variables `CHAT_*`).
#[derive(Clone, Debug)]
pub struct Konfig {
    /// `CHAT_ADRESSE`, listen address (default `127.0.0.1:8080`).
    pub adresse: String,
    /// `CHAT_ONION_ADRESSE`, second listen address only for the Tor onion service (BA-20); requests
    /// on it carry [`begrenzung::Onion`] and are rate-limited by account/device, not by IP.
    pub onion_adresse: Option<String>,
    /// `CHAT_DATEN`, data directory with `chat.db` and `dateien/` (default `./daten`).
    pub daten: PathBuf,
    /// `CHAT_REGISTRIERUNG`, default registration mode; the CLI setting in the DB overrides it.
    pub registrierung: Registrierung,
    /// `CHAT_AUFBEWAHRUNG_TAGE`, max days an undelivered item or blob is kept (D-06, default 4).
    pub aufbewahrung_tage: u64,
    /// `CHAT_APPLE_APPS`, app ids `TEAMID.bundle`: which iOS app opens invite links (FE-15; the
    /// attestation reads the same variable).
    pub apple_apps: Vec<String>,
    /// `CHAT_VERTRAUTER_PROXY`, socket IP of `cloudflared`; only then `CF-Connecting-IP` counts.
    pub vertrauter_proxy: Option<IpAddr>,
    /// `CHAT_EINLADUNGEN_PRO_KONTO`, open registration invites per account (default 5).
    pub einladungen_pro_konto: u32,
    /// `CHAT_VAPID_PRIVAT` (access entry `vapid`, field `privat`) + `CHAT_VAPID_KONTAKT`
    /// (default `https://chat.marlonmagdich.de`); push is off without it (BA-09).
    pub vapid: Option<Arc<push::Vapid>>,
    /// `CHAT_FCM_DIENSTKONTO` (access entry `fcm-dienstkonto`, field `json`; JSON or base64 of
    /// it): Firebase service account for Android pushes (BA-14); FCM is off without it.
    pub fcm: Option<Arc<fcm::Dienstkonto>>,
    /// Tests only (no env var): FCM endpoint of a local fake instead of Google.
    pub fcm_basis: Option<String>,
    /// `CHAT_APNS_SCHLUESSEL` (access entry `apns-schluessel`, the `.p8`) with
    /// `CHAT_APNS_SCHLUESSEL_ID`, `CHAT_APNS_TEAM`, `CHAT_APNS_THEMA`, `CHAT_APNS_UMGEBUNG`:
    /// iOS pushes (BA-21); APNs is off without them.
    pub apns: Option<Arc<apns::Zugang>>,
    /// Tests only (no env var): APNs endpoint of a local fake.
    pub apns_basis: Option<String>,
    /// Tests only (no env var): accept `http://127.0.0.1` Web Push endpoints.
    pub push_lokal: bool,
    /// `CHAT_MIN_FREI_MB`: free space the data directory keeps; below it new deposits and
    /// uploads are refused (PB-06, default 1024 MiB, 0 = off). Stored in bytes.
    pub min_frei: u64,
    /// Bytes an account may deposit per day (PB-06, default 256 MiB).
    pub quote_einwurf: u64,
    /// Bytes of blobs an account may upload per day (PB-06, default 1 GiB).
    pub quote_dateien: u64,
    /// WebSocket: `anmelden` must succeed within this time (PB-07, default 10 s).
    pub ws_anmeldefrist: std::time::Duration,
    /// WebSocket ping interval; silent for 2.5 intervals → closed (PB-07, default 30 s).
    pub ws_ping: std::time::Duration,
    /// `CHAT_ATTESTIERUNG` (`pflicht`/`aus`): new devices need App Attest / Play Integrity
    /// (BA-21, D-27). The server binary defaults to `pflicht`; `Konfig::default()` (tests,
    /// library use) to off. `aus` is the rollback switch.
    pub attestierung: bool,
    /// Attestation verifier ([`attest::Echt`] from `CHAT_APPLE_*`, `CHAT_PLAY_INTEGRITY_*`,
    /// `CHAT_ANDROID_*`; tests inject a fake).
    pub pruefer: Arc<dyn attest::Pruefer>,
    /// `CHAT_GERAETE_SCHLUESSEL` (access entry `geraete-signatur`, base64 of 64 bytes): signs
    /// device confirmations ([`bestaetigung`]); without it none are issued.
    pub geraeteschluessel: Option<Arc<bestaetigung::Schluessel>>,
}

impl Default for Konfig {
    fn default() -> Self {
        Self {
            adresse: "127.0.0.1:8080".into(),
            onion_adresse: None,
            daten: "./daten".into(),
            registrierung: Registrierung::Einladung,
            aufbewahrung_tage: 4,
            apple_apps: Vec::new(),
            vertrauter_proxy: None,
            einladungen_pro_konto: 5,
            vapid: None,
            fcm: None,
            fcm_basis: None,
            apns: None,
            apns_basis: None,
            push_lokal: false,
            min_frei: 1024 * 1024 * 1024,
            quote_einwurf: 256 * 1024 * 1024,
            quote_dateien: 1024 * 1024 * 1024,
            ws_anmeldefrist: std::time::Duration::from_secs(10),
            ws_ping: std::time::Duration::from_secs(30),
            attestierung: false,
            pruefer: attest::standard(),
            geraeteschluessel: None,
        }
    }
}

impl Konfig {
    pub fn aus_umgebung() -> Result<Self, String> {
        let mut k = Self::default();
        let var = |n: &str| std::env::var(n).ok().filter(|v| !v.is_empty());
        if let Some(v) = var("CHAT_ADRESSE") {
            k.adresse = v;
        }
        if let Some(v) = var("CHAT_ONION_ADRESSE") {
            k.onion_adresse = Some(v);
        }
        if let Some(v) = var("CHAT_DATEN") {
            k.daten = v.into();
        }
        if let Some(v) = var("CHAT_REGISTRIERUNG") {
            k.registrierung = Registrierung::lesen(&v)
                .ok_or("CHAT_REGISTRIERUNG must be 'einladung' or 'offen'")?;
        }
        if let Some(v) = var("CHAT_AUFBEWAHRUNG_TAGE") {
            k.aufbewahrung_tage = v
                .parse()
                .ok()
                .filter(|t| (1..=4).contains(t))
                .ok_or("CHAT_AUFBEWAHRUNG_TAGE must be 1..=4 (D-06)")?;
        }
        if let Some(v) = var("CHAT_VERTRAUTER_PROXY") {
            k.vertrauter_proxy = Some(v.parse().map_err(|_| "CHAT_VERTRAUTER_PROXY: not an IP")?);
        }
        if let Some(v) = var("CHAT_EINLADUNGEN_PRO_KONTO") {
            k.einladungen_pro_konto = v.parse().map_err(|_| "CHAT_EINLADUNGEN_PRO_KONTO")?;
        }
        if let Some(v) = var("CHAT_MIN_FREI_MB") {
            let mb: u64 = v.parse().map_err(|_| "CHAT_MIN_FREI_MB")?;
            k.min_frei = mb.saturating_mul(1024 * 1024);
        }
        if let Some(v) = var("CHAT_VAPID_PRIVAT") {
            let kontakt =
                var("CHAT_VAPID_KONTAKT").unwrap_or_else(|| "https://chat.marlonmagdich.de".into());
            k.vapid = Some(Arc::new(push::Vapid::lesen(&v, kontakt)?));
        }
        if let Some(v) = var("CHAT_FCM_DIENSTKONTO") {
            let json = json_oder_base64(v, "CHAT_FCM_DIENSTKONTO")?;
            k.fcm = Some(Arc::new(fcm::Dienstkonto::lesen(&json, false)?));
        }
        if let Some(p8) = var("CHAT_APNS_SCHLUESSEL") {
            let pflicht = |n: &str| var(n).ok_or_else(|| format!("{n} missing (APNs)"));
            let entwicklung = match var("CHAT_APNS_UMGEBUNG").as_deref() {
                None | Some("produktion") => false,
                Some("entwicklung") => true,
                _ => return Err("CHAT_APNS_UMGEBUNG must be 'produktion' or 'entwicklung'".into()),
            };
            k.apns = Some(Arc::new(apns::Zugang::lesen(
                &p8,
                &pflicht("CHAT_APNS_SCHLUESSEL_ID")?,
                &pflicht("CHAT_APNS_TEAM")?,
                &pflicht("CHAT_APNS_THEMA")?,
                entwicklung,
            )?));
        }
        k.attestierung = match var("CHAT_ATTESTIERUNG").as_deref() {
            None | Some("pflicht") => true,
            Some("aus") => false,
            _ => return Err("CHAT_ATTESTIERUNG must be 'pflicht' or 'aus'".into()),
        };
        let liste = |n: &str| -> Vec<String> {
            var(n)
                .map(|v| {
                    v.split(',')
                        .map(|t| t.trim().to_owned())
                        .filter(|t| !t.is_empty())
                        .collect()
                })
                .unwrap_or_default()
        };
        k.apple_apps = liste("CHAT_APPLE_APPS");
        let mut echt = attest::Echt {
            apple_apps: k.apple_apps.clone(),
            apple_entwicklung: var("CHAT_APPLE_ENTWICKLUNG").as_deref() == Some("an"),
            google: None,
        };
        // Play Integrity: own service account, else the FCM one (same Google project).
        let konto = match var("CHAT_PLAY_INTEGRITY_DIENSTKONTO") {
            Some(v) => Some(Arc::new(fcm::Dienstkonto::lesen(
                &json_oder_base64(v, "CHAT_PLAY_INTEGRITY_DIENSTKONTO")?,
                false,
            )?)),
            None => k.fcm.clone(),
        };
        if let (Some(konto), Some(paket)) = (konto, var("CHAT_ANDROID_PAKET")) {
            echt.google = Some(attest::google::PlayIntegrity::neu(
                konto,
                attest::google::Regeln {
                    paket,
                    zertifikate: liste("CHAT_ANDROID_ZERTIFIKATE"),
                },
                None,
            ));
        }
        k.pruefer = Arc::new(echt);
        if let Some(v) = var("CHAT_GERAETE_SCHLUESSEL") {
            use base64::Engine;
            let mut b = base64::engine::general_purpose::STANDARD
                .decode(v.trim())
                .map_err(|_| "CHAT_GERAETE_SCHLUESSEL: not base64")?;
            let s = bestaetigung::Schluessel::aus_geheimnis(&b);
            b.fill(0);
            k.geraeteschluessel = Some(Arc::new(s?));
        }
        Ok(k)
    }

    pub fn datenbank(&self) -> PathBuf {
        self.daten.join("chat.db")
    }

    pub fn dateien(&self) -> PathBuf {
        self.daten.join("dateien")
    }
}

/// A JSON key file, or its base64 form (single-line `.env`).
fn json_oder_base64(v: String, name: &str) -> Result<String, String> {
    if v.trim_start().starts_with('{') {
        return Ok(v);
    }
    use base64::Engine;
    let b = base64::engine::general_purpose::STANDARD
        .decode(v.trim())
        .map_err(|_| format!("{name}: neither JSON nor base64"))?;
    String::from_utf8(b).map_err(|_| format!("{name}: not UTF-8"))
}

/// Stored device linking package.
pub struct Kopplungspaket {
    /// Expiry in unix seconds.
    pub ablauf: u64,
    /// Account that stored it (cap of open channels per account, PB-05).
    pub konto: i64,
    /// Sealed package.
    pub paket: Vec<u8>,
}

/// Shared server state.
pub struct Innen {
    pub konfig: Konfig,
    db: Mutex<Connection>,
    pub uhr: Arc<dyn Uhr>,
    /// Login/registration challenges: HMAC key and replay cache (PB-04). Memory only.
    pub herausforderungen: herausforderung::Herausforderungen,
    /// Device linking packages by channel. Memory only.
    pub kopplungen: Mutex<HashMap<[u8; 16], Kopplungspaket>>,
    /// Device tickets: SHA-256(ticket) → (account, expiry). Memory only.
    pub geraete_tickets: Mutex<HashMap<[u8; 32], (i64, u64)>>,
    /// Rate-limit counters (memory only).
    pub begrenzer: begrenzung::Begrenzer,
    /// „New item“ notifications for WebSocket subscribers (no content).
    pub neu: tokio::sync::broadcast::Sender<relais::Postfach>,
    /// Ephemeral typing signals for online subscribers (AE-23): memory only, never stored.
    pub fluechtig: tokio::sync::broadcast::Sender<relais::Fluechtig>,
    /// Push providers, online devices, wake-up throttle (BA-09).
    pub push: push::Verteiler,
    /// Open WebSockets per address block (PB-07). Memory only.
    pub ws_verbindungen: Mutex<HashMap<String, u32>>,
}

/// Longest wait of the health check for the database connection; the container check gives up
/// after 3 s (D-45).
const DB_WARTEZEIT: Duration = Duration::from_secs(2);
const DB_ABSTAND: Duration = Duration::from_millis(20);

#[derive(Clone)]
pub struct Zustand(Arc<Innen>);

impl std::ops::Deref for Zustand {
    type Target = Innen;
    fn deref(&self) -> &Innen {
        &self.0
    }
}

impl Zustand {
    pub fn neu(konfig: Konfig, conn: Connection, uhr: Arc<dyn Uhr>) -> Self {
        let push = push::Verteiler::neu(&konfig);
        Self(Arc::new(Innen {
            push,
            konfig,
            db: Mutex::new(conn),
            uhr,
            herausforderungen: herausforderung::Herausforderungen::default(),
            kopplungen: Mutex::default(),
            geraete_tickets: Mutex::default(),
            ws_verbindungen: Mutex::default(),
            begrenzer: begrenzung::Begrenzer::default(),
            neu: tokio::sync::broadcast::channel(1024).0,
            fluechtig: tokio::sync::broadcast::channel(1024).0,
        }))
    }

    /// Opens the database in the configured data directory.
    pub fn oeffnen(konfig: Konfig, uhr: Arc<dyn Uhr>) -> Result<Self, String> {
        std::fs::create_dir_all(konfig.dateien()).map_err(|e| format!("data dir: {e}"))?;
        let conn = db::oeffnen(&konfig.datenbank()).map_err(|e| format!("database: {e}"))?;
        if let Some(s) = &konfig.geraeteschluessel {
            bestaetigung::nachtragen(&conn, s).map_err(|e| format!("device confirmations: {e}"))?;
        }
        Ok(Self::neu(konfig, conn, uhr))
    }

    /// The single database connection; every request is short, so a mutex serialises writes
    /// and makes each handler's transaction atomic with respect to all others.
    pub fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Health check (D-45): the database can be read. Takes at most `DB_WARTEZEIT` in total,
    /// whether the connection, the file lock or the disk is slow; the queries run off the async
    /// workers and hold the connection only while reading. The error text is for the log only.
    pub async fn db_pruefen(&self) -> Result<(), String> {
        let ende = tokio::time::Instant::now() + DB_WARTEZEIT;
        while tokio::time::Instant::now() < ende {
            let z = self.clone();
            let mut versuch = tokio::task::spawn_blocking(move || z.db_versuch(ende));
            match tokio::time::timeout_at(ende, &mut versuch).await {
                // A result that arrives together with the deadline is too late.
                Ok(Ok(Ok(true))) if tokio::time::Instant::now() < ende => return Ok(()),
                Ok(Ok(Ok(_))) => {}
                Ok(Ok(Err(e))) => return Err(e.to_string()),
                Ok(Err(e)) => return Err(e.to_string()),
                Err(_) => {
                    // Drops an attempt that is still queued.
                    versuch.abort();
                    break;
                }
            }
            let weiter = tokio::time::Instant::now() + DB_ABSTAND;
            tokio::time::sleep_until(weiter.min(ende)).await;
        }
        Err("busy".into())
    }

    /// One read without waiting for a lock; `false` if the connection or the file is busy or
    /// the attempt starts after `ende` (it may have been queued).
    fn db_versuch(&self, ende: tokio::time::Instant) -> rusqlite::Result<bool> {
        if tokio::time::Instant::now() >= ende {
            return Ok(false);
        }
        match self.db.try_lock() {
            Ok(c) => db::lesbar(&c),
            Err(TryLockError::Poisoned(e)) => db::lesbar(&e.into_inner()),
            Err(TryLockError::WouldBlock) => Ok(false),
        }
    }

    /// Current unix time in seconds.
    pub fn jetzt(&self) -> u64 {
        self.uhr.jetzt()
    }

    /// Today's day number.
    pub fn heute(&self) -> i64 {
        db::tag(self.jetzt())
    }
}

/// Cryptographically secure random bytes.
pub fn zufall<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("OS random source");
    b
}

/// SHA-256.
pub fn hash(daten: &[u8]) -> [u8; 32] {
    Sha256::digest(daten).into()
}

/// base64url without padding (wire encoding of all binary values).
pub fn b64(daten: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(daten)
}

/// Decodes base64url without padding.
pub fn aus_b64(text: &str) -> Result<Vec<u8>, Fehler> {
    URL_SAFE_NO_PAD
        .decode(text)
        .map_err(|_| Fehler::Ungueltig("base64"))
}

/// Decodes base64url into exactly `N` bytes.
pub fn aus_b64_fest<const N: usize>(text: &str) -> Result<[u8; N], Fehler> {
    aus_b64(text)?
        .try_into()
        .map_err(|_| Fehler::Ungueltig("laenge"))
}

/// JSON body extractor whose rejection is the uniform `{"fehler":"ungueltig"}`.
pub struct Eingabe<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Eingabe<T> {
    type Rejection = Fehler;

    async fn from_request(anfrage: Request, zustand: &S) -> Result<Self, Fehler> {
        Json::<T>::from_request(anfrage, zustand)
            .await
            .map(|Json(t)| Self(t))
            .map_err(|_| Fehler::Ungueltig("json"))
    }
}

/// Query-string extractor with the uniform rejection (PB-11).
pub struct Abfrage<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequestParts<S> for Abfrage<T> {
    type Rejection = Fehler;

    async fn from_request_parts(teile: &mut Parts, zustand: &S) -> Result<Self, Fehler> {
        Query::<T>::from_request_parts(teile, zustand)
            .await
            .map(|Query(t)| Self(t))
            .map_err(|_| Fehler::Ungueltig("abfrage"))
    }
}

/// Path-parameter extractor with the uniform rejection (PB-11).
pub struct Pfad<T>(pub T);

impl<T: DeserializeOwned + Send, S: Send + Sync> FromRequestParts<S> for Pfad<T> {
    type Rejection = Fehler;

    async fn from_request_parts(teile: &mut Parts, zustand: &S) -> Result<Self, Fehler> {
        PfadTeil::<T>::from_request_parts(teile, zustand)
            .await
            .map(|PfadTeil(t)| Self(t))
            .map_err(|_| Fehler::Ungueltig("pfad"))
    }
}

/// Health check (D-45): 503 without a reason if the database cannot be read; the reason is
/// only in the log.
async fn gesundheit(State(z): State<Zustand>) -> (StatusCode, Json<Value>) {
    match z.db_pruefen().await {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true }))),
        Err(e) => {
            tracing::error!("database: {e}");
            let status = StatusCode::SERVICE_UNAVAILABLE;
            (status, Json(json!({ "ok": false })))
        }
    }
}

/// Full router: API plus the static notice and legal pages, wrapped in the security headers.
pub fn app(zustand: Zustand) -> Router {
    let apple_apps = zustand.konfig.apple_apps.clone();
    let api = Router::new()
        .route("/api/gesundheit", get(gesundheit))
        .merge(konto::routen())
        .merge(kopplung::routen())
        .merge(push::routen())
        .merge(meldungen::routen())
        .merge(geraete::routen())
        .merge(einladungen::routen())
        .merge(verzeichnis::routen())
        .merge(relais::routen())
        .merge(dateien::routen())
        .with_state(zustand);
    statisch::mit_kopfzeilen(api.merge(statisch::router(&apple_apps)))
}
