//! Tor transport (BA-20, D-26): Arti in the core, HTTP/1.1 and WebSocket to the server's onion
//! service. The onion address authenticates the server and encrypts end to end, so the stream
//! inside Tor is plain HTTP (`http://<onion>`, `ws://<onion>/api/ws`); no TLS, no DNS, and no
//! request ever leaves outside Tor. Failures are `KlientFehler::tor()`. Tor is always on (D-34):
//! there is no switch and no fallback to a direct connection; a stuck or failed bootstrap ends
//! in [`TorPhase::Fehler`] with a [`TorFehlerart`] for the app's „Verbindungsprobleme“ screen.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use arti_client::config::TorClientConfigBuilder;
use arti_client::{BootstrapBehavior, DormantMode, TorClient};
use futures_util::StreamExt;
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use tor_rtcompat::PreferredRuntime;

use super::{Anfrage, Antwort, Kanal, Methode, Transport, Zukunft};
use crate::fehler::{Ergebnis, KlientFehler};

/// First connection: bootstrap (directory download) plus onion rendezvous.
pub const ZEITLIMIT_VERBINDEN: Duration = Duration::from_secs(90);
/// One request once the stream is open.
pub const ZEITLIMIT_ANFRAGE: Duration = Duration::from_secs(60);
/// Largest response body accepted (blobs are ≤ 25 MiB plus headroom).
const MAX_ANTWORT: usize = 32 * 1024 * 1024;

/// Phase of the built-in Tor client, shown in the app (start screen, settings).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TorPhase {
    /// No Tor client: only a core built for a local test server (`Klient::neu` without onion).
    Aus,
    /// Connecting to the Tor network.
    Startet,
    /// Ready; requests go through Tor.
    Bereit,
    /// Bootstrap is stuck (e.g. Tor blocked on this network).
    Blockiert,
    /// Tor failed or did not finish in time; requests fail until a retry succeeds.
    Fehler,
}

/// Why Tor is not ready, for the troubleshooting screen (D-34).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TorFehlerart {
    /// The bootstrap did not finish within [`ZEITLIMIT_VERBINDEN`].
    Zeitlimit,
    /// Arti reports a blockage (no network, Tor blocked, clock skew …).
    Blockiert,
    /// The Tor client could not be created or its bootstrap failed.
    Start,
}

/// Bootstrap state for the UI: phase, progress 0–100 and a German one-liner.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TorStatus {
    pub phase: TorPhase,
    pub prozent: u8,
    pub text: String,
    /// Set in `Blockiert` and `Fehler`.
    pub art: Option<TorFehlerart>,
    /// Technical detail for „Status-Details“ (Arti's blockage or error, no personal data).
    pub details: String,
}

/// Longest detail text passed to the app.
const MAX_DETAILS: usize = 300;

impl TorStatus {
    pub fn aus() -> Self {
        Self {
            phase: TorPhase::Aus,
            prozent: 0,
            text: "Ohne Tor (nur lokaler Testserver).".into(),
            art: None,
            details: String::new(),
        }
    }

    pub(crate) fn startet(prozent: u8) -> Self {
        Self {
            phase: TorPhase::Startet,
            prozent,
            text: format!("Verbindung mit dem Tor-Netzwerk wird aufgebaut ({prozent} %) …"),
            art: None,
            details: String::new(),
        }
    }

    pub(crate) fn bereit() -> Self {
        Self {
            phase: TorPhase::Bereit,
            prozent: 100,
            text: "Verbunden über Tor.".into(),
            art: None,
            details: String::new(),
        }
    }

    pub(crate) fn blockiert(prozent: u8, details: &str) -> Self {
        Self {
            phase: TorPhase::Blockiert,
            prozent,
            text: "Das Tor-Netzwerk ist von hier aus gerade nicht erreichbar. Die App versucht es \
                   weiter."
                .into(),
            art: Some(TorFehlerart::Blockiert),
            details: kuerzen(details),
        }
    }

    pub(crate) fn fehler(art: TorFehlerart, prozent: u8, details: &str) -> Self {
        let text = match art {
            TorFehlerart::Zeitlimit => "Die Verbindung über Tor hat zu lange gedauert.",
            TorFehlerart::Blockiert => "Das Tor-Netzwerk ist von hier aus nicht erreichbar.",
            TorFehlerart::Start => "Tor konnte nicht gestartet werden.",
        };
        Self {
            phase: TorPhase::Fehler,
            prozent,
            text: text.into(),
            art: Some(art),
            details: kuerzen(details),
        }
    }

    /// Next status for a bootstrap event: after a timeout or failure only `Bereit` (or a retry)
    /// leaves `Fehler`, so the troubleshooting screen does not flicker.
    pub(crate) fn folgend(&self, neu: TorStatus) -> TorStatus {
        if self.phase == TorPhase::Fehler && neu.phase != TorPhase::Bereit {
            return TorStatus {
                prozent: neu.prozent,
                details: if neu.details.is_empty() {
                    self.details.clone()
                } else {
                    neu.details
                },
                ..self.clone()
            };
        }
        neu
    }
}

fn kuerzen(s: &str) -> String {
    s.chars().take(MAX_DETAILS).collect()
}

/// German texts around Tor (one source for iOS and Android; D-34: always on, no switch).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TorTexte {
    /// Title of the Tor card in the settings.
    pub titel: String,
    /// Explanation on that card.
    pub erklaerung: String,
    /// Short note in the intro and the usage notes before registration (AE-17).
    pub hinweis: String,
    /// Push note (AE-13): push bypasses Tor.
    pub push_hinweis: String,
    /// Heading of the start screen while Tor bootstraps.
    pub start_titel: String,
    /// Title of the troubleshooting screen.
    pub fehler_titel: String,
    /// Lead text of that screen.
    pub fehler_text: String,
    /// Help points, in this order: internet, switch network, restricted networks, date/time, VPN.
    pub hilfe: Vec<String>,
    /// Heading of the technical status block.
    pub details_titel: String,
    /// Retry button (calls `tor_starten`).
    pub erneut_versuchen: String,
}

#[uniffi::export]
pub fn tor_texte() -> TorTexte {
    TorTexte {
        titel: "Verbindung über Tor".into(),
        erklaerung: "Die App verbindet sich immer über das Tor-Netzwerk mit dem Chat-Server. \
                     Dein Netzbetreiber sieht dann nicht, dass du diesen Chat nutzt, und der \
                     Server erfährt deine IP-Adresse nicht. Die Verbindung kann etwas langsamer \
                     sein."
            .into(),
        hinweis: "Die App verbindet sich über Tor – dadurch etwas langsamer, aber sicherer.".into(),
        push_hinweis: "Wichtig: Benachrichtigungen laufen auch mit Tor über Apple bzw. Google, \
                       nicht über Tor. Apple bzw. Google sehen dadurch, wann eine Nachricht für \
                       dich ankommt, aber nicht von wem und nicht den Inhalt. Wenn du das nicht \
                       möchtest, schalte die Benachrichtigungen aus; die App holt Nachrichten \
                       dann nur ab, während sie geöffnet ist."
            .into(),
        start_titel: "Sichere Verbindung wird aufgebaut".into(),
        fehler_titel: "Verbindungsprobleme".into(),
        fehler_text: "Die App erreicht den Chat-Server gerade nicht über das Tor-Netzwerk. Ohne \
                      Tor verbindet sie sich nicht – so bleibt deine IP-Adresse geschützt. Das \
                      kannst du tun:"
            .into(),
        hilfe: vec![
            "Prüfe, ob dein Gerät mit dem Internet verbunden ist, zum Beispiel indem du eine \
             Webseite öffnest."
                .into(),
            "Wechsle zwischen WLAN und Mobilfunk oder versuche ein anderes WLAN.".into(),
            "In manchen Netzen ist Tor gesperrt, etwa in Firmen-, Schul-, Hotel- oder \
             öffentlichen WLANs und in einigen Ländern. Versuche es dann über Mobilfunk."
                .into(),
            "Prüfe Datum und Uhrzeit in den Einstellungen deines Geräts: Sie sollten \
             automatisch eingestellt sein. Eine falsche Uhrzeit verhindert die Verbindung zu Tor."
                .into(),
            "Ein VPN, eine Firewall oder ein Werbeblocker kann Tor stören. Schalte sie testweise \
             aus."
                .into(),
        ],
        details_titel: "Status-Details".into(),
        erneut_versuchen: "Erneut versuchen".into(),
    }
}

/// Receives every status change (forwarded to `Beobachter::tor_geaendert`).
pub type Melder = Arc<dyn Fn(TorStatus) + Send + Sync>;

/// Validates `<56 base32>.onion` (optionally with `http://` and a trailing `/`).
pub fn onion_pruefen(adresse: &str) -> Ergebnis<String> {
    let a = adresse
        .trim()
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_ascii_lowercase();
    let name = a
        .strip_suffix(".onion")
        .ok_or_else(|| KlientFehler::intern("onion"))?;
    if name.len() != 56 || !name.bytes().all(|b| matches!(b, b'a'..=b'z' | b'2'..=b'7')) {
        return Err(KlientFehler::intern("onion"));
    }
    Ok(a)
}

/// Transport through the built-in Tor client to `onion`.
pub struct Tor {
    onion: String,
    zustand: std::path::PathBuf,
    cache: std::path::PathBuf,
    client: tokio::sync::OnceCell<Arc<TorClient<PreferredRuntime>>>,
    status: Arc<Mutex<TorStatus>>,
    melder: Option<Melder>,
    /// Counts bootstrap attempts; a watchdog or a failed bootstrap acts only for its own.
    versuch: Arc<AtomicU64>,
}

/// Shared status handle for the background tasks.
#[derive(Clone)]
struct Meldung {
    status: Arc<Mutex<TorStatus>>,
    melder: Option<Melder>,
}

impl Meldung {
    /// Applies a bootstrap event (`TorStatus::folgend`: `Fehler` sticks until `Bereit`).
    fn melden(&self, neu: TorStatus) {
        let mut s = self.status.lock().expect("tor status");
        let neu = s.folgend(neu);
        self.setzen_unter(&mut s, neu);
    }

    /// Sets the status as is (failure, retry).
    fn setzen(&self, neu: TorStatus) {
        let mut s = self.status.lock().expect("tor status");
        self.setzen_unter(&mut s, neu);
    }

    fn setzen_unter(&self, s: &mut std::sync::MutexGuard<'_, TorStatus>, neu: TorStatus) {
        if **s != neu {
            **s = neu.clone();
            if let Some(m) = &self.melder {
                m(neu);
            }
        }
    }

    fn lesen(&self) -> TorStatus {
        self.status.lock().expect("tor status").clone()
    }
}

impl Tor {
    /// Tor state and directory cache live in `verzeichnis/tor/` (app sandbox). Nothing starts
    /// until the first request or [`Tor::starten`].
    pub fn neu(onion: &str, verzeichnis: &Path, melder: Option<Melder>) -> Ergebnis<Self> {
        Ok(Self {
            onion: onion_pruefen(onion)?,
            zustand: verzeichnis.join("tor").join("zustand"),
            cache: verzeichnis.join("tor").join("cache"),
            client: tokio::sync::OnceCell::new(),
            status: Arc::new(Mutex::new(TorStatus::startet(0))),
            melder,
            versuch: Arc::new(AtomicU64::new(0)),
        })
    }

    fn meldung(&self) -> Meldung {
        Meldung {
            status: self.status.clone(),
            melder: self.melder.clone(),
        }
    }

    pub fn onion(&self) -> &str {
        &self.onion
    }

    pub fn status(&self) -> TorStatus {
        self.status.lock().expect("tor status").clone()
    }

    /// Starts one bootstrap attempt plus its watchdog: no `Bereit` within
    /// [`ZEITLIMIT_VERBINDEN`] → `Fehler` (`Zeitlimit`, or `Blockiert` while Arti reports a
    /// blockage); a failed bootstrap → `Fehler` (`Start`). Arti keeps trying in the background.
    fn anstossen(&self, client: Arc<TorClient<PreferredRuntime>>) {
        let n = self.versuch.fetch_add(1, Ordering::SeqCst) + 1;
        let (m, versuch) = (self.meldung(), self.versuch.clone());
        tokio::spawn(async move {
            if let Err(e) = client.bootstrap().await
                && versuch.load(Ordering::SeqCst) == n
            {
                let p = m.lesen().prozent;
                m.setzen(TorStatus::fehler(TorFehlerart::Start, p, &e.to_string()));
            }
        });
        let (m, versuch) = (self.meldung(), self.versuch.clone());
        tokio::spawn(async move {
            tokio::time::sleep(ZEITLIMIT_VERBINDEN).await;
            let jetzt = m.lesen();
            if versuch.load(Ordering::SeqCst) == n
                && matches!(jetzt.phase, TorPhase::Startet | TorPhase::Blockiert)
            {
                let art = if jetzt.phase == TorPhase::Blockiert {
                    TorFehlerart::Blockiert
                } else {
                    TorFehlerart::Zeitlimit
                };
                m.setzen(TorStatus::fehler(art, jetzt.prozent, &jetzt.details));
            }
        });
    }

    /// „Erneut versuchen“ (D-34): starts Tor if needed; after `Fehler` or `Blockiert` a new
    /// bootstrap attempt with a fresh watchdog. No effect while starting or ready.
    pub async fn erneut_versuchen(&self) -> Ergebnis<()> {
        let Some(c) = self.client.get() else {
            return self.starten().await.map(|_| ());
        };
        let s = self.status();
        if matches!(s.phase, TorPhase::Fehler | TorPhase::Blockiert) {
            self.meldung().setzen(TorStatus::startet(s.prozent));
            self.anstossen(c.clone());
        }
        Ok(())
    }

    /// Creates the Arti client once and bootstraps it in the background; status changes go to
    /// the melder. Idempotent.
    pub async fn starten(&self) -> Ergebnis<Arc<TorClient<PreferredRuntime>>> {
        self.client
            .get_or_try_init(|| async {
                for d in [&self.zustand, &self.cache] {
                    verzeichnis_anlegen(d)?;
                }
                let konfig = TorClientConfigBuilder::from_directories(&self.zustand, &self.cache)
                    .build()
                    .map_err(|_| KlientFehler::intern("tor konfig"))?;
                let client = TorClient::builder()
                    .config(konfig)
                    .bootstrap_behavior(BootstrapBehavior::OnDemand)
                    .create_unbootstrapped_async()
                    .await
                    .map_err(|e| {
                        self.meldung().setzen(TorStatus::fehler(
                            TorFehlerart::Start,
                            0,
                            &e.to_string(),
                        ));
                        KlientFehler::tor()
                    })?;
                // Progress → status; ends when the client is dropped.
                let mut ereignisse = client.bootstrap_events();
                let m = self.meldung();
                tokio::spawn(async move {
                    while let Some(e) = ereignisse.next().await {
                        let prozent = (e.as_frac() * 100.0).clamp(0.0, 100.0) as u8;
                        let neu = if e.ready_for_traffic() {
                            TorStatus::bereit()
                        } else if let Some(b) = e.blocked() {
                            TorStatus::blockiert(prozent, &b.to_string())
                        } else {
                            TorStatus::startet(prozent)
                        };
                        m.melden(neu);
                    }
                });
                self.anstossen(client.clone());
                Ok(client)
            })
            .await
            .cloned()
    }

    /// Background: Arti stops non-essential work (`DormantMode::Soft`); foreground: normal.
    pub fn ruhen(&self, ruhig: bool) {
        if let Some(c) = self.client.get() {
            c.set_dormant(if ruhig {
                DormantMode::Soft
            } else {
                DormantMode::Normal
            });
        }
    }

    /// One Tor stream to `<onion>:80`.
    async fn strom(&self) -> Ergebnis<arti_client::DataStream> {
        let client = self.starten().await?;
        tokio::time::timeout(
            ZEITLIMIT_VERBINDEN,
            client.connect((self.onion.as_str(), 80)),
        )
        .await
        .map_err(|_| KlientFehler::tor())?
        .map_err(|_| KlientFehler::tor())
    }

    async fn anfrage(&self, a: Anfrage) -> Ergebnis<Antwort> {
        let strom = self.strom().await?;
        let io = hyper_util::rt::TokioIo::new(strom);
        let (mut sender, verbindung) = hyper::client::conn::http1::handshake(io)
            .await
            .map_err(|_| KlientFehler::tor())?;
        let treiber = tokio::spawn(verbindung);
        let methode = match a.methode {
            Methode::Get => hyper::Method::GET,
            Methode::Post => hyper::Method::POST,
            Methode::Put => hyper::Method::PUT,
            Methode::Delete => hyper::Method::DELETE,
        };
        let mut r = hyper::Request::builder()
            .method(methode)
            .uri(&a.pfad)
            .header(hyper::header::HOST, &self.onion)
            .header(hyper::header::USER_AGENT, "SichererChat");
        if let Some(s) = &a.sitzung {
            r = r.header(hyper::header::AUTHORIZATION, format!("Bearer {s}"));
        }
        let koerper = match a.koerper {
            Some((k, typ)) => {
                r = r.header(hyper::header::CONTENT_TYPE, typ);
                Bytes::from(k)
            }
            None => Bytes::new(),
        };
        let anfrage = r
            .body(Full::new(koerper))
            .map_err(|_| KlientFehler::intern("anfrage"))?;
        let ergebnis = async {
            let antwort = sender
                .send_request(anfrage)
                .await
                .map_err(|_| KlientFehler::tor())?;
            let status = antwort.status().as_u16();
            let koerper = http_body_util::Limited::new(antwort.into_body(), MAX_ANTWORT)
                .collect()
                .await
                .map_err(|_| KlientFehler::tor())?
                .to_bytes()
                .to_vec();
            Ok(Antwort { status, koerper })
        };
        let ergebnis = tokio::time::timeout(ZEITLIMIT_ANFRAGE, ergebnis)
            .await
            .map_err(|_| KlientFehler::tor())?;
        treiber.abort();
        ergebnis
    }
}

/// Creates `d` with mode 700 (Arti refuses state directories others can write).
fn verzeichnis_anlegen(d: &Path) -> Ergebnis<()> {
    std::fs::create_dir_all(d).map_err(|_| KlientFehler::intern("tor verzeichnis"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for p in [d, d.parent().unwrap_or(d)] {
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700))
                .map_err(|_| KlientFehler::intern("tor verzeichnis"))?;
        }
    }
    Ok(())
}

impl Transport for Tor {
    fn senden(&self, a: Anfrage) -> Zukunft<'_, Ergebnis<Antwort>> {
        Box::pin(self.anfrage(a))
    }

    fn kanal(&self, pfad: &str) -> Zukunft<'_, Ergebnis<Box<dyn Kanal>>> {
        let url = format!("ws://{}{}", self.onion, pfad);
        Box::pin(async move {
            let strom = self.strom().await?;
            super::ws::ueber(&url, strom, KlientFehler::tor).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_hinweis_bei_tor_einstellung() {
        // AE-13 point 2: the Tor card states that push bypasses Tor, without playing it down.
        let t = tor_texte();
        assert_eq!(t.titel, "Verbindung über Tor");
        for teil in [
            "nicht über Tor",
            "Apple bzw. Google",
            "wann",
            "nicht von wem",
        ] {
            assert!(t.push_hinweis.contains(teil), "{teil}");
        }
    }

    #[test]
    fn hilfe_texte_ohne_umweg_ohne_tor() {
        // D-34: troubleshooting screen in German, no offer to connect without Tor.
        let t = tor_texte();
        assert_eq!(t.fehler_titel, "Verbindungsprobleme");
        assert_eq!(t.erneut_versuchen, "Erneut versuchen");
        assert_eq!(t.hilfe.len(), 5);
        for (i, teil) in [
            "Internet",
            "WLAN und Mobilfunk",
            "gesperrt",
            "Datum und Uhrzeit",
            "VPN",
        ]
        .iter()
        .enumerate()
        {
            assert!(t.hilfe[i].contains(teil), "{teil}");
        }
        let alles = format!("{t:?}");
        assert!(!alles.contains("Ohne Tor verbinden"));
        assert!(!alles.contains("Über Tor verbinden"));
    }

    #[test]
    fn fehler_bleibt_bis_bereit() {
        let f = TorStatus::fehler(TorFehlerart::Zeitlimit, 40, "");
        assert_eq!(f.art, Some(TorFehlerart::Zeitlimit));
        // later progress keeps the failure (no flickering) but updates the percent/details
        let n = f.folgend(TorStatus::blockiert(45, "clock skew"));
        assert_eq!(n.phase, TorPhase::Fehler);
        assert_eq!(n.art, Some(TorFehlerart::Zeitlimit));
        assert_eq!((n.prozent, n.details.as_str()), (45, "clock skew"));
        assert_eq!(n.folgend(TorStatus::bereit()), TorStatus::bereit());
        // while starting, events apply as is
        let s = TorStatus::startet(10).folgend(TorStatus::blockiert(12, "x"));
        assert_eq!(
            (s.phase, s.art),
            (TorPhase::Blockiert, Some(TorFehlerart::Blockiert))
        );
        assert_eq!(
            TorStatus::blockiert(1, &"a".repeat(1000)).details.len(),
            MAX_DETAILS
        );
    }

    #[test]
    fn onion_adressen() {
        let a = "zq3t42sqseby7yya6yag4jkbx3w2dbkuvlwfxwslgs6tebhsemizvvad.onion";
        assert_eq!(onion_pruefen(a).unwrap(), a);
        assert_eq!(
            onion_pruefen(&format!("http://{}/", a.to_uppercase())).unwrap(),
            a
        );
        assert!(onion_pruefen("chat.marlonmagdich.de").is_err());
        assert!(onion_pruefen("abc.onion").is_err());
        assert!(onion_pruefen(&a.replace('z', "1")).is_err());
    }
}
