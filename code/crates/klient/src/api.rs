//! Typed server endpoints (port of `web/src/lib/api.ts`, plan in `docs/protokoll.md`): JSON in
//! and out, base64url fields, `{"fehler": code}` → [`KlientFehler::Server`]. Calls that need a
//! session go through [`Api::mit`], which logs in on demand and once more after
//! `nicht_angemeldet`.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use serde_json::{Value, json};

use crate::fehler::{Ergebnis, KlientFehler};
use crate::netz::{Anfrage, Antwort, Kanal, Methode, Transport, Zukunft};
use crate::sperre::Entsperrt;

pub fn b64(b: &[u8]) -> String {
    B64.encode(b)
}

pub fn aus_b64(s: &str) -> Ergebnis<Vec<u8>> {
    B64.decode(s.trim_end_matches('='))
        .map_err(|_| KlientFehler::server("ungueltig"))
}

/// String field of a JSON reply (missing → `ungueltig`).
pub fn feld<'a>(v: &'a Value, name: &str) -> Ergebnis<&'a str> {
    v.get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| KlientFehler::server("ungueltig"))
}

/// Base64url field of a JSON reply.
pub fn feld_b64(v: &Value, name: &str) -> Ergebnis<Vec<u8>> {
    aus_b64(feld(v, name)?)
}

/// Keys and proof of a device joining the server (registration or pairing).
pub struct NeuesGeraet {
    pub ed25519: Vec<u8>,
    pub mldsa: Vec<u8>,
    pub credential: Vec<u8>,
    /// SHA-256 of the device inbox token.
    pub postfach: [u8; 32],
    pub signatur: (Vec<u8>, Vec<u8>),
}

impl NeuesGeraet {
    fn json(&self) -> Value {
        json!({
            "ed25519": b64(&self.ed25519),
            "mldsa": b64(&self.mldsa),
            "credential": b64(&self.credential),
            "postfach": b64(&self.postfach),
            "signatur_ed25519": b64(&self.signatur.0),
            "signatur_mldsa": b64(&self.signatur.1),
        })
    }
}

/// Device of the own account (`GET /api/geraete`).
pub struct EigenesGeraet {
    pub id: i64,
    pub ausweis: Vec<u8>,
    pub tag: i64,
    pub dieses: bool,
}

/// Device of another account with one key package (`GET /api/schluesselpakete/{name}`).
pub struct FremdesGeraet {
    pub ausweis: Vec<u8>,
    pub postfach: Vec<u8>,
    pub schluesselpaket: Vec<u8>,
}

/// Server API over a transport.
#[derive(Clone)]
pub struct Api {
    t: Arc<dyn Transport>,
    loeschbefehl: Arc<std::sync::Mutex<Option<Vec<u8>>>>,
    halt: Arc<tokio::sync::watch::Sender<bool>>,
}

/// Transport that can be halted (FE-13): requests and connects under way fail with a network
/// error, so whoever holds the account lock gives it back; nothing is cut off mid-encryption.
struct Haltbar {
    innen: Arc<dyn Transport>,
    halt: Arc<tokio::sync::watch::Sender<bool>>,
}

async fn bis_halt<T>(
    halt: &tokio::sync::watch::Sender<bool>,
    f: impl Future<Output = Ergebnis<T>>,
) -> Ergebnis<T> {
    let mut h = halt.subscribe();
    tokio::select! {
        biased;
        _ = h.wait_for(|an| *an) => Err(KlientFehler::netzwerk()),
        r = f => r,
    }
}

impl Transport for Haltbar {
    fn senden(&self, a: Anfrage) -> Zukunft<'_, Ergebnis<Antwort>> {
        Box::pin(bis_halt(&self.halt, self.innen.senden(a)))
    }

    fn kanal(&self, pfad: &str) -> Zukunft<'_, Ergebnis<Box<dyn Kanal>>> {
        let pfad = pfad.to_owned();
        Box::pin(async move { bis_halt(&self.halt, self.innen.kanal(&pfad)).await })
    }
}

fn fehler_aus(a: &Antwort) -> KlientFehler {
    let code = serde_json::from_slice::<Value>(&a.koerper)
        .ok()
        .and_then(|v| v.get("fehler").and_then(Value::as_str).map(str::to_owned));
    match code {
        Some(c) => KlientFehler::server(&c),
        None if a.status == 429 => KlientFehler::server("zu_viele_anfragen"),
        None if a.status >= 500 => KlientFehler::server("intern"),
        None => KlientFehler::server("ungueltig"),
    }
}

impl Api {
    pub fn neu(t: Arc<dyn Transport>) -> Self {
        let halt = Arc::new(tokio::sync::watch::Sender::new(false));
        Self {
            t: Arc::new(Haltbar {
                innen: t,
                halt: Arc::clone(&halt),
            }),
            loeschbefehl: Default::default(),
            halt,
        }
    }

    /// Halts all network calls (`true`: they fail at once, new ones too) or allows them again.
    pub(crate) fn anhalten(&self, an: bool) {
        self.halt.send_replace(an);
    }

    /// Runs `f` until the network is halted.
    pub(crate) async fn bis_halt<T>(&self, f: impl Future<Output = Ergebnis<T>>) -> Ergebnis<T> {
        bis_halt(&self.halt, f).await
    }

    /// The wipe command of the last `410 geraet_entfernt` login answer (taken once).
    pub fn loeschbefehl_nehmen(&self) -> Option<Vec<u8>> {
        self.loeschbefehl
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    pub fn transport(&self) -> &Arc<dyn Transport> {
        &self.t
    }

    /// One JSON request; any non-2xx status becomes a server error.
    pub async fn roh(
        &self,
        methode: Methode,
        pfad: &str,
        sitzung: Option<&str>,
        body: Option<&Value>,
    ) -> Ergebnis<Value> {
        let koerper = body.map(|b| {
            (
                serde_json::to_vec(b).unwrap_or_default(),
                "application/json",
            )
        });
        let a = self
            .t
            .senden(Anfrage {
                methode,
                pfad: pfad.to_owned(),
                sitzung: sitzung.map(str::to_owned),
                koerper,
            })
            .await?;
        if !(200..300).contains(&a.status) {
            return Err(fehler_aus(&a));
        }
        if a.koerper.is_empty() {
            return Ok(json!({}));
        }
        serde_json::from_slice(&a.koerper).map_err(|_| KlientFehler::server("intern"))
    }

    /// Binary request (pairing packages); returns status and body.
    pub async fn binaer(
        &self,
        methode: Methode,
        pfad: &str,
        sitzung: Option<&str>,
        body: Option<Vec<u8>>,
    ) -> Ergebnis<Antwort> {
        let koerper = body.map(|b| (b, "application/octet-stream"));
        self.t
            .senden(Anfrage {
                methode,
                pfad: pfad.to_owned(),
                sitzung: sitzung.map(str::to_owned),
                koerper,
            })
            .await
    }

    /// Request with the session of `e`; logs in first if needed and once more after
    /// `nicht_angemeldet` (expired or ended session).
    pub async fn mit(
        &self,
        e: &mut Entsperrt,
        methode: Methode,
        pfad: &str,
        body: Option<&Value>,
    ) -> Ergebnis<Value> {
        if e.server.token().is_none() {
            crate::sitzung::anmelden(self, e).await?;
        }
        match self.roh(methode, pfad, e.server.token(), body).await {
            Err(f) if f.code() == Some("nicht_angemeldet") => {
                crate::sitzung::anmelden(self, e).await?;
                self.roh(methode, pfad, e.server.token(), body).await
            }
            r => r,
        }
    }

    /// Binary request with session (same retry as [`Self::mit`]); non-2xx → error.
    pub async fn mit_binaer(
        &self,
        e: &mut Entsperrt,
        methode: Methode,
        pfad: &str,
        body: Option<Vec<u8>>,
    ) -> Ergebnis<Vec<u8>> {
        if e.server.token().is_none() {
            crate::sitzung::anmelden(self, e).await?;
        }
        let mut a = self
            .binaer(methode, pfad, e.server.token(), body.clone())
            .await?;
        if a.status == 401 {
            crate::sitzung::anmelden(self, e).await?;
            a = self.binaer(methode, pfad, e.server.token(), body).await?;
        }
        if !(200..300).contains(&a.status) {
            return Err(fehler_aus(&a));
        }
        Ok(a.koerper)
    }

    // ---- without session ----

    pub async fn herausforderung(&self) -> Ergebnis<[u8; 32]> {
        let v = self
            .roh(Methode::Post, "/api/herausforderung", None, None)
            .await?;
        feld_b64(&v, "herausforderung")?
            .try_into()
            .map_err(|_| KlientFehler::server("ungueltig"))
    }

    /// Whether `name` is free; in invite mode needs a valid invite.
    pub async fn name_frei(&self, name: &str, einladung: &str) -> Ergebnis<bool> {
        let e = if einladung.is_empty() {
            Value::Null
        } else {
            json!(einladung)
        };
        let v = self
            .roh(
                Methode::Post,
                "/api/name",
                None,
                Some(&json!({ "name": name, "einladung": e })),
            )
            .await?;
        v.get("frei")
            .and_then(Value::as_bool)
            .ok_or_else(|| KlientFehler::server("ungueltig"))
    }

    /// Registers the account with its first device; returns the session token.
    pub async fn registrieren(
        &self,
        name: &str,
        einladung: &str,
        h: &[u8; 32],
        g: &NeuesGeraet,
        attest: Option<Value>,
    ) -> Ergebnis<String> {
        let e = if einladung.is_empty() {
            Value::Null
        } else {
            json!(einladung)
        };
        let body = json!({ "name": name, "einladung": e, "herausforderung": b64(h),
            "geraet": g.json(), "attestierung": attest });
        let v = self
            .roh(Methode::Post, "/api/konto", None, Some(&body))
            .await?;
        Ok(feld(&v, "sitzung")?.to_owned())
    }

    /// Challenge login; returns the session token.
    pub async fn anmelden(
        &self,
        ed25519: &[u8],
        h: &[u8; 32],
        sig: &(Vec<u8>, Vec<u8>),
    ) -> Ergebnis<String> {
        let body = json!({
            "ed25519": b64(ed25519),
            "herausforderung": b64(h),
            "signatur_ed25519": b64(&sig.0),
            "signatur_mldsa": b64(&sig.1),
        });
        let a = self
            .t
            .senden(Anfrage {
                methode: Methode::Post,
                pfad: "/api/anmeldung".into(),
                sitzung: None,
                koerper: Some((
                    serde_json::to_vec(&body).unwrap_or_default(),
                    "application/json",
                )),
            })
            .await?;
        if a.status == 410 {
            // Removed device with a queued wipe command (BA-21 T06); the caller verifies it.
            let befehl = serde_json::from_slice::<Value>(&a.koerper)
                .ok()
                .and_then(|v| {
                    v.get("loeschbefehl")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .and_then(|b| aus_b64(&b).ok());
            *self.loeschbefehl.lock().unwrap_or_else(|e| e.into_inner()) = befehl;
            return Err(KlientFehler::server("geraet_entfernt"));
        }
        if !(200..300).contains(&a.status) {
            return Err(fehler_aus(&a));
        }
        let v: Value =
            serde_json::from_slice(&a.koerper).map_err(|_| KlientFehler::server("intern"))?;
        Ok(feld(&v, "sitzung")?.to_owned())
    }

    /// New linked device joins with the ticket; returns session token and account name.
    pub async fn geraet_hinzufuegen(
        &self,
        ticket: &[u8],
        h: &[u8; 32],
        g: &NeuesGeraet,
        attest: Option<Value>,
    ) -> Ergebnis<(String, String)> {
        let body = json!({ "ticket": b64(ticket), "herausforderung": b64(h), "geraet": g.json(),
            "attestierung": attest });
        let v = self
            .roh(Methode::Post, "/api/geraete", None, Some(&body))
            .await?;
        Ok((
            feld(&v, "sitzung")?.to_owned(),
            feld(&v, "name")?.to_owned(),
        ))
    }

    /// New device: the pairing package on `kanal`, or `None` while none is there.
    pub async fn kopplung_abholen(&self, kanal: &[u8]) -> Ergebnis<Option<Vec<u8>>> {
        let a = self
            .binaer(
                Methode::Get,
                &format!("/api/kopplung/{}", b64(kanal)),
                None,
                None,
            )
            .await?;
        match a.status {
            200 => Ok(Some(a.koerper)),
            204 | 404 => Ok(None),
            _ => Err(fehler_aus(&a)),
        }
    }

    /// Ends the session on the server (best effort).
    pub async fn abmelden(&self, token: &str) {
        let _ = self
            .roh(Methode::Post, "/api/abmeldung", Some(token), None)
            .await;
    }
}
