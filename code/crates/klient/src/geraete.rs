//! Device level of a contact (BA-21, D-27): „App (geprüft)“ or „Gerät mit Warnung“.
//!
//! The directory (`GET /api/verzeichnis/{name}`) lists each device's inbox certificate with the
//! server's signed confirmation (`kern::geraetebestaetigung`). Only devices co-signed by the
//! contact's stored identity count. The level is „App (geprüft)“ only if every such device has a
//! valid confirmation of level app under the pinned server key; a confirmation with warning, a
//! missing or an invalid one gives „Gerät mit Warnung“.

use serde_json::Value;

use crate::Klient;
use crate::api::aus_b64;
use crate::fehler::Ergebnis;
use crate::kontakte;
use crate::konto::url_teil;
use crate::netz::Methode;

/// The server's device-confirmation public key (`ed25519 ‖ ml-dsa-65`, access entry
/// `geraete-signatur`, SHA-256 `0603e9f8…3935353a`; `server geraeteschluessel`).
pub const GERAETESCHLUESSEL: &[u8] = include_bytes!("geraeteschluessel.bin");

/// Level shown per account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Geraetestufe {
    /// „App (geprüft)“
    App,
    /// „Gerät mit Warnung“
    Warnung,
}

/// German label of a level.
#[uniffi::export]
pub fn geraetestufe_text(stufe: Geraetestufe) -> String {
    match stufe {
        Geraetestufe::App => "App (geprüft)",
        Geraetestufe::Warnung => "Gerät mit Warnung",
    }
    .into()
}

/// Level of one device from its confirmation.
pub fn stufe_pruefen(
    schluessel: &[u8],
    ausweis: &[u8],
    bestaetigung: Option<&[u8]>,
) -> Geraetestufe {
    match bestaetigung.map(|b| kern::geraetebestaetigung::pruefen(schluessel, ausweis, b)) {
        Some(Ok(kern::geraetebestaetigung::Stufe::App)) => Geraetestufe::App,
        _ => Geraetestufe::Warnung,
    }
}

/// Level of an account: app only if there is a device and all are app.
pub fn konto_stufe(geraete: impl IntoIterator<Item = Geraetestufe>) -> Geraetestufe {
    let mut alle = geraete.into_iter().peekable();
    if alle.peek().is_none() {
        return Geraetestufe::Warnung;
    }
    if alle.all(|s| s == Geraetestufe::App) {
        Geraetestufe::App
    } else {
        Geraetestufe::Warnung
    }
}

/// Levels of the directory answer `v` for devices co-signed by `gehoert`.
pub fn aus_verzeichnis(
    v: &Value,
    schluessel: &[u8],
    gehoert: impl Fn(&[u8]) -> bool,
) -> Vec<Geraetestufe> {
    let leer = Vec::new();
    let ausweise = v.get("ausweise").and_then(Value::as_array).unwrap_or(&leer);
    let bestaetigungen = v
        .get("bestaetigungen")
        .and_then(Value::as_array)
        .unwrap_or(&leer);
    ausweise
        .iter()
        .enumerate()
        .filter_map(|(i, a)| {
            let a = aus_b64(a.as_str()?).ok()?;
            if !gehoert(&a) {
                return None;
            }
            let b = bestaetigungen
                .get(i)
                .and_then(Value::as_str)
                .and_then(|b| aus_b64(b).ok());
            Some(stufe_pruefen(schluessel, &a, b.as_deref()))
        })
        .collect()
}

#[uniffi::export(async_runtime = "tokio")]
impl Klient {
    /// Device level of contact `name` (fetched from the directory, checked against the pinned
    /// server key).
    pub async fn kontakt_geraetestufe(&self, name: String) -> Ergebnis<Geraetestufe> {
        let e = self.offen().await?;
        let k = kontakte::zu_name(&e.tresor, &name)?.ok_or_else(kontakte::nicht_gefunden)?;
        let identitaet = aus_b64(&k.identitaet)?;
        self.stufe_von(e, &name, &identitaet).await
    }

    /// Device level of group member `name` with identity `identitaet` (base64, as in
    /// `MitgliedAnsicht`) – also for members who are no contacts. Devices whose credential does
    /// not belong to that identity are ignored like for contacts.
    pub async fn mitglied_geraetestufe(
        &self,
        name: String,
        identitaet: String,
    ) -> Ergebnis<Geraetestufe> {
        let e = self.offen().await?;
        let identitaet = aus_b64(&identitaet)?;
        self.stufe_von(e, &name, &identitaet).await
    }
}

impl Klient {
    async fn stufe_von(
        &self,
        mut e: tokio::sync::MappedMutexGuard<'_, crate::Entsperrt>,
        name: &str,
        identitaet: &[u8],
    ) -> Ergebnis<Geraetestufe> {
        let v = self
            .api
            .mit(
                &mut e,
                Methode::Get,
                &format!("/api/verzeichnis/{}", url_teil(name)),
                None,
            )
            .await?;
        let schluessel = self.geraeteschluessel();
        let stufen = aus_verzeichnis(&v, &schluessel, |a| e.kern.ausweis_von(a, identitaet));
        Ok(konto_stufe(stufen))
    }
}

impl Klient {
    /// Pinned key, or the one a test set ([`Klient::geraeteschluessel_fuer_tests`]).
    fn geraeteschluessel(&self) -> Vec<u8> {
        self.test_geraeteschluessel
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(|| GERAETESCHLUESSEL.to_vec())
    }

    /// Tests: the server's key differs from the pinned production key.
    #[doc(hidden)]
    pub fn geraeteschluessel_fuer_tests(&self, oeffentlich: Vec<u8>) {
        *self
            .test_geraeteschluessel
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(oeffentlich);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::api::b64;

    #[test]
    fn stufen() {
        let g = kern::release::neu().unwrap();
        let o = kern::release::oeffentlich(&g).unwrap();
        let app =
            kern::geraetebestaetigung::erstellen(&g, b"a", kern::geraetebestaetigung::Stufe::App)
                .unwrap();
        let warn = kern::geraetebestaetigung::erstellen(
            &g,
            b"b",
            kern::geraetebestaetigung::Stufe::Warnung,
        )
        .unwrap();
        assert_eq!(stufe_pruefen(&o, b"a", Some(&app)), Geraetestufe::App);
        assert_eq!(stufe_pruefen(&o, b"b", Some(&warn)), Geraetestufe::Warnung);
        assert_eq!(stufe_pruefen(&o, b"b", Some(&app)), Geraetestufe::Warnung);
        assert_eq!(stufe_pruefen(&o, b"a", None), Geraetestufe::Warnung);
        assert_eq!(
            stufe_pruefen(GERAETESCHLUESSEL, b"a", Some(&app)),
            Geraetestufe::Warnung
        );
        let v = json!({
            "ausweise": [b64(b"a"), b64(b"b"), b64(b"fremd")],
            "bestaetigungen": [b64(&app), null, b64(&app)],
        });
        assert_eq!(
            aus_verzeichnis(&v, &o, |a| a != b"fremd"),
            vec![Geraetestufe::App, Geraetestufe::Warnung]
        );
        assert_eq!(
            konto_stufe(aus_verzeichnis(&v, &o, |a| a == b"a")),
            Geraetestufe::App
        );
        assert_eq!(
            konto_stufe(aus_verzeichnis(&v, &o, |a| a != b"fremd")),
            Geraetestufe::Warnung
        );
        assert_eq!(konto_stufe([]), Geraetestufe::Warnung);
        assert_eq!(GERAETESCHLUESSEL.len(), kern::release::OEFFENTLICH_LAENGE);
        assert_eq!(geraetestufe_text(Geraetestufe::App), "App (geprüft)");
    }
}
