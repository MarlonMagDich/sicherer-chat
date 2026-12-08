//! Remote wipe (AE-09 3): an own device orders another one to wipe itself.
//!
//! Format and signatures: `kern::loeschbefehl` (account-signed, bound to the target device id),
//! sealed as envelope art 5 into the target's device inbox. The receiver checks it while
//! fetching the inbox (`beziehung::umschlag_verarbeiten`); a valid command stops the run and
//! [`ausfuehren`] wipes like the emergency passphrase: Remove proposals for this device's leaf in
//! every group, `DELETE /api/geraete/{own id}`, all local files. Invalid commands are dropped.
//! The settings UI for the sender follows in BA-21.

use serde_json::json;

use crate::Klient;
use crate::api::{aus_b64, b64};
use crate::beziehung::geraete_abrufen;
use crate::fehler::{Ergebnis, KlientFehler};
use crate::nachrichten::{Lauf, mit_lauf};

/// Checks a wipe command from the device inbox; a valid one marks the run.
pub fn pruefen(l: &mut Lauf<'_>, nutzlast: &[u8]) -> Ergebnis<()> {
    if l.e.kern.loeschbefehl_pruefen(nutzlast).is_ok() {
        l.loeschbefehl = true;
    }
    Ok(())
}

/// Wipes this device after a valid command (called outside the state lock).
pub async fn ausfuehren(k: &Klient) {
    let Some(k) = k.selbst.upgrade() else {
        return;
    };
    let Some(e) = k.zustand.lock().await.take() else {
        return;
    };
    let w = k.clone();
    // Own task: neither a lock nor the end of the background loop may cut the wipe short.
    let aufgabe = tokio::spawn(async move {
        w.hintergrund_beenden();
        *w.kopplung.lock().expect("kopplung") = None;
        w.wischen(e, true).await;
        if let Some(b) = &w.beobachter {
            b.gesperrt();
        }
    });
    *k.loeschung.lock().expect("loeschung") = Some(aufgabe);
}

#[uniffi::export(async_runtime = "tokio")]
impl Klient {
    /// Orders the own device `geraet` (MLS device id from `geraete()`) to wipe itself the next
    /// time it fetches its inbox. It then also removes itself on the server.
    pub async fn geraet_fernloeschen(&self, geraet: String) -> Ergebnis<()> {
        let ziel: [u8; 16] = aus_b64(&geraet)?
            .try_into()
            .map_err(|_| KlientFehler::eingabe("Dieses Gerät gibt es nicht."))?;
        mit_lauf!(
            self,
            l,
            async {
                if ziel == l.e.kern.geraet_id() {
                    return Err(KlientFehler::eingabe(
                        "Dieses Gerät kannst du hier nicht aus der Ferne löschen.",
                    ));
                }
                let name = l.e.daten.name.clone();
                let selbst = l.e.kern.identitaet()?;
                let mut ziel_geraet = None;
                for g in geraete_abrufen(l.api, l.e, &name).await? {
                    if l.e.kern.ausweis_geraet(&g.ausweis).ok() == Some(ziel) {
                        ziel_geraet = Some(g);
                    }
                }
                let g = ziel_geraet
                    .ok_or_else(|| KlientFehler::eingabe("Dieses Gerät gibt es nicht."))?;
                let befehl = l.e.kern.loeschbefehl_erstellen(&ziel, l.jetzt())?;
                let daten = l.e.kern.verschliessen(
                    &g.ausweis,
                    &selbst,
                    kern::umschlag::Art::Loeschbefehl,
                    &befehl,
                )?;
                l.relais
                .anfrage(
                    l.api,
                    l.e,
                    "einwerfen",
                    json!({ "ziel": "geraet", "postfach": b64(&g.postfach), "daten": b64(&daten) }),
                )
                .await?;
                Ok(())
            }
            .await
        )
    }
}
