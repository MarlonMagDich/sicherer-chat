//! Tor transport (BA-20, D-26): Arti in the core, HTTP/1.1 and WebSocket to the server's onion
//! service. The onion address authenticates the server and encrypts end to end, so the stream
//! inside Tor is plain HTTP (`http://<onion>`, `ws://<onion>/api/ws`); no TLS, no DNS, and no
//! request ever leaves outside Tor. Failures are `KlientFehler::tor()`; this transport never
//! falls back to a direct connection (that is only `Wahl` after the user confirmed).

use std::path::Path;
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

/// Phase of the built-in Tor client, shown in the app (setting „Über Tor verbinden“).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TorPhase {
    /// Tor is not used (setting off, or direct connection confirmed for this run).
    Aus,
    /// Connecting to the Tor network.
    Startet,
    /// Ready; requests go through Tor.
    Bereit,
    /// Bootstrap is stuck (e.g. Tor blocked on this network).
    Blockiert,
    /// Tor failed; requests fail until it recovers or the user decides.
    Fehler,
}

/// Bootstrap state for the UI: phase, progress 0–100 and a German one-liner.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TorStatus {
    pub phase: TorPhase,
    pub prozent: u8,
    pub text: String,
}

impl TorStatus {
    pub fn aus() -> Self {
        Self {
            phase: TorPhase::Aus,
            prozent: 0,
            text: "Tor ist ausgeschaltet.".into(),
        }
    }

    fn startet(prozent: u8) -> Self {
        Self {
            phase: TorPhase::Startet,
            prozent,
            text: format!("Verbindung mit dem Tor-Netzwerk wird aufgebaut ({prozent} %) …"),
        }
    }

    fn bereit() -> Self {
        Self {
            phase: TorPhase::Bereit,
            prozent: 100,
            text: "Verbunden über Tor.".into(),
        }
    }

    fn blockiert(prozent: u8) -> Self {
        Self {
            phase: TorPhase::Blockiert,
            prozent,
            text: "Das Tor-Netzwerk ist von hier aus nicht erreichbar. Möglicherweise wird Tor \
                   in diesem Netz blockiert."
                .into(),
        }
    }

    fn fehler() -> Self {
        Self {
            phase: TorPhase::Fehler,
            prozent: 0,
            text: "Tor konnte nicht gestartet werden.".into(),
        }
    }
}

/// German texts of the Tor setting and the failure dialog (one source for iOS and Android).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TorTexte {
    /// Label of the switch.
    pub einstellung: String,
    /// Explanation under the switch.
    pub erklaerung: String,
    /// Short note in the intro and the usage notes before registration (AE-17).
    pub hinweis: String,
    /// Push note (AE-13): always shown with the switch, push bypasses Tor.
    pub push_hinweis: String,
    /// Title of the dialog after a Tor failure.
    pub fehler_titel: String,
    /// Body of that dialog.
    pub fehler_text: String,
    /// Button that confirms the direct connection (calls `ohne_tor_verbinden`).
    pub ohne_tor: String,
    /// Button that keeps waiting for Tor.
    pub weiter_versuchen: String,
}

#[uniffi::export]
pub fn tor_texte() -> TorTexte {
    TorTexte {
        einstellung: "Über Tor verbinden".into(),
        erklaerung: "Die App verbindet sich über das Tor-Netzwerk mit dem Chat-Server. Dein \
                     Netzbetreiber sieht dann nicht, dass du diesen Chat nutzt, und der Server \
                     erfährt deine IP-Adresse nicht. Die Verbindung kann etwas langsamer sein."
            .into(),
        hinweis: "Die App verbindet sich über Tor – dadurch etwas langsamer, aber sicherer.".into(),
        push_hinweis: "Wichtig: Benachrichtigungen laufen auch mit Tor über Apple bzw. Google, \
                       nicht über Tor. Apple bzw. Google sehen dadurch, wann eine Nachricht für \
                       dich ankommt, aber nicht von wem und nicht den Inhalt. Wenn du das nicht \
                       möchtest, schalte die Benachrichtigungen aus; die App holt Nachrichten \
                       dann nur ab, während sie geöffnet ist."
            .into(),
        fehler_titel: "Keine Verbindung über Tor".into(),
        fehler_text: "Der Chat-Server ist über das Tor-Netzwerk gerade nicht erreichbar. Du \
                      kannst es weiter versuchen oder dich bis zum nächsten App-Start ohne Tor \
                      verbinden. Ohne Tor sieht der Server deine IP-Adresse."
            .into(),
        ohne_tor: "Ohne Tor verbinden".into(),
        weiter_versuchen: "Weiter versuchen".into(),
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
        })
    }

    pub fn onion(&self) -> &str {
        &self.onion
    }

    pub fn status(&self) -> TorStatus {
        self.status.lock().expect("tor status").clone()
    }

    fn melden(status: &Arc<Mutex<TorStatus>>, melder: &Option<Melder>, neu: TorStatus) {
        let mut s = status.lock().expect("tor status");
        if *s != neu {
            *s = neu.clone();
            drop(s);
            if let Some(m) = melder {
                m(neu);
            }
        }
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
                    .map_err(|_| {
                        Self::melden(&self.status, &self.melder, TorStatus::fehler());
                        KlientFehler::tor()
                    })?;
                // Progress → status; ends when the client is dropped.
                let mut ereignisse = client.bootstrap_events();
                let (status, melder) = (self.status.clone(), self.melder.clone());
                tokio::spawn(async move {
                    while let Some(e) = ereignisse.next().await {
                        let prozent = (e.as_frac() * 100.0).clamp(0.0, 100.0) as u8;
                        let neu = if e.ready_for_traffic() {
                            TorStatus::bereit()
                        } else if e.blocked().is_some() {
                            TorStatus::blockiert(prozent)
                        } else {
                            TorStatus::startet(prozent)
                        };
                        Self::melden(&status, &melder, neu);
                    }
                });
                let c = client.clone();
                let (status, melder) = (self.status.clone(), self.melder.clone());
                tokio::spawn(async move {
                    if c.bootstrap().await.is_err() {
                        Self::melden(&status, &melder, TorStatus::fehler());
                    }
                });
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
        // AE-13 point 2: the Tor setting states that push bypasses Tor, without playing it down.
        let t = tor_texte();
        assert_eq!(t.einstellung, "Über Tor verbinden");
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
