//! Device pairing (port of `konto.ts` `kopplung*`/`geraetKoppeln`, `geraet.ts`, `geraete.ts`;
//! server `kopplung.rs`, `geraete.rs`; R-11):
//!
//! 1. New device: kern creates the ephemeral X-Wing key, its device key and a channel; the app
//!    shows the QR `SCGERAET1:<base64url kern Kopplungscode>` ([`Klient::kopplung_starten`]).
//! 2. Existing device: scans, fetches a one-time server ticket, seals account identity, the
//!    co-signed credential and the pairing data (ticket, Konto-Gruppe and sync items,
//!    `kontogruppe.rs`) to the QR key and stores the envelope on the channel
//!    (`PUT /api/kopplung/{kanal}`, [`Klient::geraet_koppeln`]).
//! 3. New device: polls for it ([`Klient::kopplung_abwarten`]), registers with the ticket
//!    (`POST /api/geraete`), sets up its store with its own passphrase and uploads key packages
//!    ([`Klient::kopplung_abschliessen`]).
//! 4. Existing device: waits until the new device is listed, then adds it to every chat
//!    (`geraeteabgleich.rs`, retried until its key packages are online).
//!
//! Attestation (D-27, BA-21): the app's [`Attestierung`] attests over SHA-256 of the signed
//! registration/pairing message (contains the server challenge); sent as `attestierung`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::api::{aus_b64, b64, feld, feld_b64};
use crate::entsperren::PlattformFehler;
use crate::fehler::{Ergebnis, KlientFehler};
use crate::konto::{self, Einstellungen, Geraetedaten, Kontodaten};
use crate::netz::Methode;
use crate::{Klient, verbinden};

/// Prefix of the pairing QR.
pub const PRAEFIX: &str = "SCGERAET1:";
/// The server keeps a pairing package for 10 minutes.
pub const KOPPLUNG_DAUER: Duration = Duration::from_secs(600);
/// Poll interval while waiting.
pub const ABFRAGE: Duration = Duration::from_secs(2);

/// Pairing data sealed to the new device (JSON, compatible with the web client's `v: 1`).
#[derive(Serialize, Deserialize)]
struct Kopplungsdaten {
    v: u8,
    /// One-time server ticket (base64url, 32 bytes).
    ticket: String,
    /// Sync snapshot: Konto-Gruppe and items (`kontogruppe::kopplungsdaten`).
    #[serde(
        default,
        rename = "kontoGruppe",
        skip_serializing_if = "Option::is_none"
    )]
    konto_gruppe: Option<Value>,
    #[serde(default)]
    eintraege: Vec<Value>,
}

/// Record holding a received sync snapshot until it is applied right after unlock.
pub const STAND: &str = "kopplung_stand";

/// Pairing in progress on the new device.
pub struct NeueKopplung {
    kern: kern::kopplung::Kopplung,
    paket: Option<Vec<u8>>,
}

/// Device of the own account as listed under „Geräte“.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GeraetAnsicht {
    /// Server device id.
    pub id: i64,
    /// MLS device id (base64url).
    pub geraet: String,
    /// Day added (days since the Unix epoch).
    pub tag: i64,
    pub dieses: bool,
    /// Name synced between the own devices (empty = none set).
    pub name: String,
}

/// Platform attestation (D-27), implemented by the app (BA-22/BA-24). Called from a background
/// thread; may block while the platform API answers.
#[uniffi::export(with_foreign)]
pub trait Attestierung: Send + Sync {
    /// Attests this app installation over `client_daten_hash` (SHA-256 of the message the server
    /// checks, 32 bytes). iOS: `DCAppAttestService.generateKey` + `attestKey(_:clientDataHash:)`
    /// → `art` „apple“, `daten` = base64 of the attestation object. Android: Play Integrity
    /// standard request with `requestHash` = base64url (no padding) of the hash → `art`
    /// „google“, `daten` = the token. `warnung`: the app's own jailbreak/root checks found
    /// something.
    fn attestieren(&self, client_daten_hash: Vec<u8>) -> Result<AttestNachweis, PlattformFehler>;
}

/// Answer of [`Attestierung::attestieren`].
#[derive(Debug, Clone, uniffi::Record)]
pub struct AttestNachweis {
    pub art: String,
    pub daten: String,
    pub warnung: bool,
}

/// The `attestierung` field for registration/pairing over `nachricht`; `None` without a
/// platform attestation (the server then refuses while enforcement is on).
pub(crate) async fn attestierung(
    a: Option<Arc<dyn Attestierung>>,
    nachricht: &[u8],
) -> Ergebnis<Option<Value>> {
    let Some(a) = a else {
        return Ok(None);
    };
    let h = Sha256::digest(nachricht).to_vec();
    let n = verbinden(
        tokio::task::spawn_blocking(move || {
            a.attestieren(h).map_err(|_| {
                KlientFehler::eingabe("Dieses Gerät konnte nicht als echte App bestätigt werden.")
            })
        })
        .await,
    )?;
    Ok(Some(
        json!({ "art": n.art, "daten": n.daten, "warnung": n.warnung }),
    ))
}

/// Channel and code of a pairing QR; `None` if it is none of this app.
pub fn qr_lesen(text: &str) -> Option<(Vec<u8>, [u8; 16])> {
    let code = aus_b64(text.trim().strip_prefix(PRAEFIX)?).ok()?;
    // TLS layout: u8 version = 1 ‖ [16] channel ‖ … (checked fully by the kern).
    if code.len() < 17 + 33 || code[0] != 1 {
        return None;
    }
    let kanal = code[1..17].try_into().ok()?;
    Some((code, kanal))
}

fn fehlgeschlagen() -> KlientFehler {
    KlientFehler::kopplung("Die Kopplung ist fehlgeschlagen. Bitte zeige einen neuen Code an.")
}

async fn eigene_geraete(k: &Klient) -> Ergebnis<Vec<GeraetAnsicht>> {
    let mut o = k.offen().await?;
    let v = k
        .api
        .mit(&mut o, Methode::Get, "/api/geraete", None)
        .await?;
    let mut aus = Vec::new();
    for g in v
        .get("geraete")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let ausweis = feld_b64(g, "ausweis")?;
        aus.push(GeraetAnsicht {
            id: g.get("id").and_then(Value::as_i64).unwrap_or(0),
            geraet: b64(&o.kern.ausweis_geraet(&ausweis)?),
            tag: g.get("tag").and_then(Value::as_i64).unwrap_or(0),
            dieses: g.get("dieses").and_then(Value::as_bool).unwrap_or(false),
            name: String::new(),
        });
    }
    let s = crate::abgleich::stand_lesen(&o.tresor)?;
    for g in &mut aus {
        g.name = s
            .eintraege
            .get(&format!("geraet:{}", g.geraet))
            .and_then(|e| crate::abgleich::geraetename_lesen(&e.w))
            .unwrap_or_default();
    }
    Ok(aus)
}

#[uniffi::export(async_runtime = "tokio")]
impl Klient {
    /// New device, step 1: QR text to show.
    pub fn kopplung_starten(&self) -> Ergebnis<String> {
        let k = kern::kopplung::Kopplung::neu()?;
        let qr = format!("{PRAEFIX}{}", b64(&k.code()?));
        *self.kopplung.lock().expect("kopplung") = Some(NeueKopplung {
            kern: k,
            paket: None,
        });
        Ok(qr)
    }

    /// New device, step 2: waits (up to 10 minutes) for the existing device's package; false
    /// after the time ran out or when cancelled.
    pub async fn kopplung_abwarten(&self) -> Ergebnis<bool> {
        let kanal = match self.kopplung.lock().expect("kopplung").as_ref() {
            Some(k) if k.paket.is_some() => return Ok(true),
            Some(k) => k.kern.kanal(),
            None => return Err(fehlgeschlagen()),
        };
        let ende = Instant::now() + KOPPLUNG_DAUER;
        loop {
            if let Some(p) = self.api.kopplung_abholen(&kanal).await? {
                return match self.kopplung.lock().expect("kopplung").as_mut() {
                    Some(k) if k.kern.kanal() == kanal => {
                        k.paket = Some(p);
                        Ok(true)
                    }
                    _ => Ok(false),
                };
            }
            if Instant::now() >= ende || self.kopplung.lock().expect("kopplung").is_none() {
                return Ok(false);
            }
            tokio::time::sleep(ABFRAGE).await;
        }
    }

    /// Cancels a pairing in progress on the new device.
    pub fn kopplung_abbrechen(&self) {
        *self.kopplung.lock().expect("kopplung") = None;
    }

    /// New device, step 3: opens the package, joins the account with the ticket, sets up the
    /// local store with `passphrase` and uploads key packages. Unlocked afterwards.
    pub async fn kopplung_abschliessen(self: Arc<Self>, passphrase: String) -> Ergebnis<()> {
        let passphrase = Zeroizing::new(passphrase);
        crate::passphrase::pruefen(&passphrase)?;
        let neu = self
            .kopplung
            .lock()
            .expect("kopplung")
            .take()
            .ok_or_else(fehlgeschlagen)?;
        let umschlag = neu.paket.ok_or_else(fehlgeschlagen)?;
        let (kern, roh) = neu
            .kern
            .abschliessen(&umschlag)
            .map_err(|_| fehlgeschlagen())?;
        let d: Kopplungsdaten = serde_json::from_slice(&roh).map_err(|_| fehlgeschlagen())?;
        let ticket: [u8; 32] = aus_b64(&d.ticket)
            .ok()
            .and_then(|t| t.try_into().ok())
            .ok_or_else(fehlgeschlagen)?;
        if d.v != 1 {
            return Err(fehlgeschlagen());
        }
        let g = Geraetedaten::neu(&kern)?;
        let h = self.api.herausforderung().await?;
        let nachricht = kern.geraet_nachricht(&h, &g.postfach, &g.credential, &ticket)?;
        let attest = attestierung(self.attestierer(), &nachricht).await?;
        let signatur = kern.geraet_signieren(&h, &g.postfach, &g.credential, &ticket)?;
        let (sitzung, name) = self
            .api
            .geraet_hinzufuegen(&ticket, &h, &g.geraet(&kern, signatur), attest)
            .await?;
        if name != kern.benutzername() {
            return Err(fehlgeschlagen());
        }
        let daten = Kontodaten {
            v: 1,
            name,
            postfach_token: Zeroizing::new(b64(g.token.as_ref())),
            einstellungen: Einstellungen::default(),
            einladungen: Default::default(),
            stumm: Default::default(),
            quittungen_aus: false,
            quittungen_chats: Default::default(),
        };
        self.sperren().await;
        let (v, argon2) = (self.verzeichnis().to_owned(), self.argon2);
        let stand = (d.konto_gruppe.is_some() || !d.eintraege.is_empty())
            .then(|| serde_json::to_vec(&d).unwrap_or_default());
        let e = verbinden(
            tokio::task::spawn_blocking(move || {
                let e = konto::einrichten(&v, kern, daten, &passphrase, sitzung, argon2)?;
                if let Some(s) = stand {
                    e.tresor.schreiben(STAND, &s)?;
                }
                Ok(e)
            })
            .await,
        )?;
        self.uebernehmen(e).await;
        Ok(())
    }

    /// Existing device: answers a new device's pairing QR and waits (up to 10 minutes) until the
    /// new device has joined; returns it.
    pub async fn geraet_koppeln(&self, qr: String) -> Ergebnis<GeraetAnsicht> {
        let (code, kanal) = qr_lesen(&qr)
            .ok_or_else(|| KlientFehler::kopplung("Das ist kein Kopplungscode dieser App."))?;
        let vorher: Vec<String> = eigene_geraete(self)
            .await?
            .into_iter()
            .map(|g| g.geraet)
            .collect();
        crate::nachrichten::mit_lauf!(self, l, {
            let v = self
                .api
                .mit(l.e, Methode::Post, "/api/geraete/ticket", None)
                .await?;
            let ticket = feld(&v, "ticket")?.to_owned();
            let d = crate::kontogruppe::kopplungsdaten(&mut l, &ticket).await?;
            let o = &mut *l.e;
            let daten =
                Zeroizing::new(serde_json::to_vec(&d).map_err(|_| KlientFehler::intern("json"))?);
            let umschlag = o
                .kern
                .kopplung_verschliessen(&code, &daten)
                .map_err(|_| KlientFehler::kopplung("Der Kopplungscode ist ungültig."))?;
            self.api
                .mit_binaer(
                    o,
                    Methode::Put,
                    &format!("/api/kopplung/{}", b64(&kanal)),
                    Some(umschlag),
                )
                .await?;
            Ok::<_, KlientFehler>(())
        })?;
        let ende = Instant::now() + KOPPLUNG_DAUER;
        loop {
            tokio::time::sleep(ABFRAGE).await;
            let liste = eigene_geraete(self).await?;
            if let Some(neu) = liste.iter().find(|g| !vorher.contains(&g.geraet)).cloned() {
                // The new device uploads its key packages right after joining; retry until it
                // is a leaf of every chat (or give up after a minute, the next sync retries).
                let ids: Vec<String> = liste.into_iter().map(|g| g.geraet).collect();
                for _ in 0..30 {
                    let offen = crate::nachrichten::mit_lauf!(self, l, {
                        crate::geraeteabgleich::geraete_abgleichen(&mut l, Some(ids.clone())).await
                    })?;
                    if offen.is_empty() {
                        break;
                    }
                    tokio::time::sleep(ABFRAGE).await;
                }
                return Ok(neu);
            }
            if Instant::now() >= ende {
                return Err(KlientFehler::kopplung(
                    "Das neue Gerät hat sich nicht gemeldet. Bitte versuche es noch einmal.",
                ));
            }
        }
    }

    /// Devices of this account.
    pub async fn geraete(&self) -> Ergebnis<Vec<GeraetAnsicht>> {
        eigene_geraete(self).await
    }

    /// Removes another device of this account on the server (sessions, key packages, inbox).
    /// Its leaves then leave every chat by commit, its name item is deleted.
    pub async fn geraet_entfernen(&self, id: i64) -> Ergebnis<()> {
        if eigene_geraete(self)
            .await?
            .iter()
            .any(|g| g.id == id && g.dieses)
        {
            return Err(KlientFehler::server("eigenes_geraet"));
        }
        // Without the target's device id no wipe command can be built: refuse instead of
        // removing the device without wiping it.
        let geraet = eigene_geraete(self)
            .await?
            .into_iter()
            .find(|g| g.id == id)
            .ok_or_else(|| KlientFehler::server("nicht_gefunden"))?
            .geraet;
        let ziel: [u8; 16] = aus_b64(&geraet)
            .ok()
            .and_then(|g| <[u8; 16]>::try_from(g).ok())
            .ok_or_else(|| KlientFehler::server("ungueltig"))?;
        crate::nachrichten::mit_lauf!(self, l, {
            // Account-signed command; the lost device gets the wipe command at its next
            // login attempt (BA-21 T06).
            let h = l.api.herausforderung().await?;
            let (ed, ml) = l.e.kern.geraet_entfernen_signieren(&h, id)?;
            let loeschbefehl = b64(&l.e.kern.loeschbefehl_erstellen(&ziel, l.jetzt())?);
            let body = json!({
                "herausforderung": b64(&h),
                "signatur_ed25519": b64(&ed),
                "signatur_mldsa": b64(&ml),
                "loeschbefehl": loeschbefehl,
            });
            l.api
                .mit(
                    l.e,
                    Methode::Delete,
                    &format!("/api/geraete/{id}"),
                    Some(&body),
                )
                .await?;
            // Its leaves leave every chat by commit, so it cannot read the next epoch.
            let _ = crate::geraeteabgleich::geraete_abgleichen(&mut l, None).await;
            crate::kontogruppe::eintrag_setzen(&mut l, &format!("geraet:{geraet}"), Value::Null)?;
            Ok(())
        })
    }

    /// Renames a device of this account (synced to the own devices; the server knows no names).
    pub async fn geraet_umbenennen(&self, geraet: String, name: String) -> Ergebnis<()> {
        let n = name.trim().to_owned();
        if n.is_empty() || n.chars().count() > crate::abgleich::MAX_GERAETENAME {
            return Err(KlientFehler::eingabe(
                "Der Gerätename muss 1 bis 40 Zeichen haben.",
            ));
        }
        crate::nachrichten::mit_lauf!(self, l, {
            crate::kontogruppe::eintrag_setzen(
                &mut l,
                &format!("geraet:{geraet}"),
                serde_json::json!({ "name": n }),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr() {
        let k = kern::kopplung::Kopplung::neu().unwrap();
        let text = format!("{PRAEFIX}{}", b64(&k.code().unwrap()));
        let (code, kanal) = qr_lesen(&text).unwrap();
        assert_eq!(kanal, k.kanal());
        assert_eq!(code, k.code().unwrap());
        assert!(qr_lesen("SCGERAET1:AAAA").is_none());
        assert!(qr_lesen("hallo").is_none());
    }
}
