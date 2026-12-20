//! Account-level calls of the core (split from `lib.rs`, BA-33 T01): name, settings,
//! invitations, deleting the account.

use crate::Klient;
use crate::fehler::Ergebnis;
use crate::konto::{self, Einladung, Einladungen, Einstellungen};

#[uniffi::export(async_runtime = "tokio")]
impl Klient {
    pub async fn benutzername(&self) -> Ergebnis<String> {
        Ok(self.offen().await?.daten.name.clone())
    }

    /// Whether `name` is still free (needs a valid invite in invite mode).
    pub async fn name_frei(&self, name: String, einladung: String) -> Ergebnis<bool> {
        self.api.name_frei(&name, einladung.trim()).await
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
