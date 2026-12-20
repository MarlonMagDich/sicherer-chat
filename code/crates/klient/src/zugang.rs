//! Unlocking and unlock factors (split from `lib.rs`, BA-33 T01): account creation, unlock
//! with passphrase, device key or passkey, managing the factors and the passphrase.

use std::sync::Arc;

use zeroize::Zeroizing;

use crate::entsperren::{Entsperrweg, Huellen, Passkeys, Plattformschluessel};
use crate::fehler::{Ergebnis, KlientFehler};
use crate::{Klient, entsperren, konto, kopplung, tresor, verbinden};

impl Klient {
    pub(crate) fn huellen(&self) -> Ergebnis<Huellen> {
        let h = Huellen::laden(&self.verzeichnis)?.ok_or_else(|| {
            KlientFehler::entsperren("Auf diesem Gerät ist kein Konto eingerichtet.")
        })?;
        Ok(h.mit_argon2(self.argon2.0, self.argon2.1))
    }

    pub(crate) async fn entsperrt_mit(
        self: &Arc<Self>,
        s: Ergebnis<tresor::Speicherschluessel>,
    ) -> Ergebnis<()> {
        let s = s?;
        let v = self.verzeichnis.clone();
        let e = verbinden(tokio::task::spawn_blocking(move || konto::oeffnen(&v, s)).await)?;
        self.uebernehmen(e).await;
        Ok(())
    }

    pub(crate) fn plattform(&self) -> Ergebnis<Arc<dyn Plattformschluessel>> {
        self.plattform.clone().ok_or_else(|| {
            KlientFehler::entsperren("Entsperren mit diesem Gerät ist hier nicht verfügbar.")
        })
    }

    pub(crate) fn passkeys(&self) -> Ergebnis<Arc<dyn Passkeys>> {
        self.passkeys.clone().ok_or_else(|| {
            KlientFehler::entsperren("Sicherheitsschlüssel sind hier nicht verfügbar.")
        })
    }
}

#[uniffi::export(async_runtime = "tokio")]
impl Klient {
    /// Whether this device holds an account.
    pub fn eingerichtet(&self) -> bool {
        tresor::vorhanden(&self.verzeichnis) && entsperren::pfad(&self.verzeichnis).exists()
    }

    /// Whether the core is unlocked.
    pub async fn ist_offen(&self) -> bool {
        self.ist_attrappe() || self.zustand.lock().await.is_some()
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
        crate::passphrase::generiert_pruefen(&neu)?;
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
}
