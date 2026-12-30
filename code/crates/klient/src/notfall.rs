//! Emergency passphrase (AE-09 1) and the device wipe shared with the remote wipe (`fernloeschen`).
//!
//! The emergency passphrase is an extra wrapper (`Entsperrart::Notfall`) of the same store key.
//! Entered in the passphrase field it unlocks into a decoy view – empty lists, every other
//! action fails like offline – while the device wipes itself in the background:
//!
//! 1. delete `huellen.json`, the platform key and the failed-attempt file: from here on the
//!    store cannot be opened again, the key lives only in this process;
//! 2. best effort online (bounded by [`ONLINE_FRIST`]): a Remove proposal for this device's leaf
//!    in every group (another member commits it) and `DELETE /api/geraete/{own id}` (sessions,
//!    key packages, inbox; own other devices remove the leaf from 1:1 chats on their next sync);
//! 3. close and delete the SQLCipher database (`-wal`/`-shm`/`-journal` too).
//!
//! Both passphrase wrappers are always derived when an emergency wrapper exists, so the unlock
//! time does not tell which one was entered.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::api::{aus_b64, b64};
use crate::entsperren::Entsperrart;
use crate::fehler::{Ergebnis, KlientFehler};
use crate::nachrichten::Lauf;
use crate::nachrichten::inhalt::Chat;
use crate::netz::Methode;
use crate::sperre::Entsperrt;
use crate::{Klient, konto, verbinden};

/// Upper bound for the online part of a wipe; the local wipe follows in any case.
pub const ONLINE_FRIST: Duration = Duration::from_secs(20);

impl Klient {
    /// Decoy view after the emergency passphrase: lists are empty, actions fail like offline.
    pub(crate) fn ist_attrappe(&self) -> bool {
        self.attrappe.load(Ordering::Relaxed)
    }

    /// Unlocked with the emergency passphrase: decoy view now, wipe in the background.
    pub(crate) async fn notfall_ausloesen(self: &Arc<Self>, s: crate::tresor::Speicherschluessel) {
        self.attrappe.store(true, Ordering::Relaxed);
        let k = Arc::clone(self);
        let aufgabe = tokio::spawn(async move {
            // Step 1 first: without the wrappers the store is unreadable from now on.
            k.schluessel_vernichten();
            let v = k.verzeichnis.clone();
            match verbinden(tokio::task::spawn_blocking(move || konto::oeffnen(&v, s)).await) {
                Ok(e) => k.wischen(e, true).await,
                Err(_) => k.dateien_loeschen(),
            }
        });
        *self.loeschung.lock().expect("loeschung") = Some(aufgabe);
    }

    /// Deletes the wrapper file, the platform key and the failed-attempt counter.
    fn schluessel_vernichten(&self) {
        let _ = crate::entsperren::loeschen(&self.verzeichnis, self.plattform.as_ref());
        crate::fehlversuche::loeschen(&self.verzeichnis);
        crate::ausgang::vermerk_loeschen(&self.verzeichnis);
    }

    /// Deletes every file of the account on this device.
    pub(crate) fn dateien_loeschen(&self) {
        self.schluessel_vernichten();
        let _ = crate::tresor::loeschen(&self.verzeichnis);
    }

    /// Wipes this device with the opened state `e` (emergency passphrase or remote wipe):
    /// online part bounded by [`ONLINE_FRIST`], then everything local.
    pub(crate) async fn wischen(&self, mut e: Entsperrt, gruppen_verlassen: bool) {
        self.schluessel_vernichten();
        let versatz = self.versatz.load(Ordering::Relaxed);
        let online = async {
            let mut l = Lauf::neu(&self.api, &self.relais, &mut e, versatz);
            if gruppen_verlassen {
                gruppen_verlassen_alle(&mut l).await;
            }
            let _ = geraet_abmelden(&mut l).await;
        };
        let _ = tokio::time::timeout(ONLINE_FRIST, online).await;
        self.relais.sperren().await;
        drop(e);
        self.dateien_loeschen();
    }

    /// Waits for a wipe started now or within the next 10 s (tests; the app keeps the decoy
    /// view or shows the setup screen).
    #[doc(hidden)]
    pub async fn loeschung_abwarten(&self) {
        for _ in 0..200 {
            let h = self.loeschung.lock().expect("loeschung").take();
            if let Some(h) = h {
                let _ = h.await;
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

/// A Remove proposal for this device's leaf in every group it still takes part in.
async fn gruppen_verlassen_alle(l: &mut Lauf<'_>) {
    let Ok(gruppen) = crate::gruppen::liste::alle(&l.e.tresor) else {
        return;
    };
    for g in gruppen.into_iter().filter(|g| g.verlassen.is_none()) {
        let Ok(c) = crate::nachrichten::chat_laden(l, &g.gruppe) else {
            continue;
        };
        if c.beendet || c.gestoert {
            continue;
        }
        let _ = geraet_verlassen(l, &c).await;
    }
}

async fn geraet_verlassen(l: &mut Lauf<'_>, c: &Chat) -> Ergebnis<()> {
    let g = aus_b64(&c.gruppe)?;
    let epoche = l.e.kern.epoche(&g)?;
    let erwartet = l.e.kern.mitglieder(&g)?.len();
    let v = l.e.kern.geraet_verlassen(&g)?;
    let mut a = crate::nachrichten::teilnahme::teilnahme(l.e, &c.gruppe)?.ziel();
    a["epoche"] = json!(epoche);
    a["commit"] = json!(false);
    a["erwartet"] = json!(erwartet);
    a["daten"] = json!(b64(&v));
    a["still"] = json!(true);
    l.relais.anfrage(l.api, l.e, "einwerfen", a).await?;
    Ok(())
}

/// `DELETE /api/geraete/{own id}`: the server forgets this device and its session.
async fn geraet_abmelden(l: &mut Lauf<'_>) -> Ergebnis<()> {
    let v = l.api.mit(l.e, Methode::Get, "/api/geraete", None).await?;
    let id = v
        .get("geraete")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|g| g.get("dieses").and_then(Value::as_bool) == Some(true))
        .and_then(|g| g.get("id").and_then(Value::as_i64))
        .ok_or_else(|| KlientFehler::intern("eigenes geraet"))?;
    l.api
        .mit(l.e, Methode::Delete, &format!("/api/geraete/{id}"), None)
        .await?;
    Ok(())
}

#[uniffi::export(async_runtime = "tokio")]
impl Klient {
    /// Whether an emergency passphrase is set.
    pub fn notfall_eingerichtet(&self) -> Ergebnis<bool> {
        Ok(self.huellen()?.hat(Entsperrart::Notfall))
    }

    /// Sets or replaces the emergency passphrase (unlocked; the normal passphrase confirms).
    /// It must differ from the normal passphrase.
    pub async fn notfall_setzen(&self, passphrase: String, notfall: String) -> Ergebnis<()> {
        let (passphrase, notfall) = (Zeroizing::new(passphrase), Zeroizing::new(notfall));
        crate::passphrase::generiert_pruefen(&notfall)?;
        let o = self.offen().await?;
        let (mut h, s) = (self.huellen()?, o.schluessel.clone());
        drop(o);
        verbinden(
            tokio::task::spawn_blocking(move || {
                h.mit_passphrase(&passphrase)?;
                if h.mit_passphrase(&notfall).is_ok() {
                    return Err(KlientFehler::eingabe(
                        "Die Notfall-Passphrase muss sich von deiner Passphrase unterscheiden.",
                    ));
                }
                h.notfall_setzen(&s, &notfall)
            })
            .await,
        )
    }

    /// Removes the emergency passphrase.
    pub async fn notfall_entfernen(&self) -> Ergebnis<()> {
        drop(self.offen().await?);
        let mut h = self.huellen()?;
        let ids: Vec<String> = h
            .wege()
            .into_iter()
            .filter(|w| w.art == Entsperrart::Notfall)
            .map(|w| w.id)
            .collect();
        for id in ids {
            h.entfernen(&id, None)?;
        }
        Ok(())
    }
}
