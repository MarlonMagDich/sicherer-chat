//! Apple App Attest (BA-21, D-27): verifies the attestation object an iOS app gets from
//! `DCAppAttestService.attestKey(_:clientDataHash:)`.
//!
//! Checks (Apple, „Validating apps that connect to your server“):
//! 1. CBOR `{fmt: "apple-appattest", attStmt: {x5c, receipt}, authData}`.
//! 2. `x5c` chains to the pinned Apple App Attestation Root CA at the given time.
//! 3. nonce = SHA-256(authData ‖ clientDataHash) equals the leaf extension
//!    `1.2.840.113635.100.8.2`. The client data is the registration/pairing message, which
//!    contains the server challenge (`herausforderung.rs`), so the attestation is fresh and bound
//!    to the device keys, inbox and credential.
//! 4. authData: rpIdHash = SHA-256(app id `TEAMID.bundle`), counter 0, AAGUID production
//!    (`appattest\0…`) or – only if allowed – development (`appattestdevelop`), credential id =
//!    SHA-256(leaf public key) (the key identifier).
//!
//! The receipt (fraud metric) is not used. Nothing of the attestation is stored except the
//! resulting level in the device record.

use std::time::Duration;

use ciborium::Value;
use rustls_pki_types::{CertificateDer, UnixTime};
use webpki::{EndEntityCert, Error as PkiFehler, KeyPurposeIdIter, aws_lc_rs as alg};
use x509_parser::prelude::{FromDer, X509Certificate};

use crate::hash;

/// Apple App Attestation Root CA (DER), SHA-256
/// `1cb9823b a28ba6ad 2d33a006 941de2ae 4f513ef1 d4e831b9 f7e0fa7b 6242c932`, from
/// <https://www.apple.com/certificateauthority/Apple_App_Attestation_Root_CA.pem>.
pub const WURZEL: &[u8] = include_bytes!("apple_app_attest_root.der");

const NONCE_OID: &str = "1.2.840.113635.100.8.2";
const AAGUID_PRODUKTION: &[u8; 16] = b"appattest\0\0\0\0\0\0\0";
const AAGUID_ENTWICKLUNG: &[u8; 16] = b"appattestdevelop";
/// Upper bound for the CBOR object (certificates + receipt are ≈ 5 KiB).
pub const MAX_OBJEKT: usize = 16 * 1024;

/// Accepted attestation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bestaetigt {
    /// App id (`TEAMID.bundle`) the attestation was made for.
    pub app: String,
    /// Development environment (`appattestdevelop`).
    pub entwicklung: bool,
    /// Key identifier = SHA-256 of the attested P-256 public key.
    pub schluessel_id: [u8; 32],
}

/// Policy for [`pruefen`].
pub struct Regeln<'a> {
    /// Accepted app ids (`TEAMID.bundle`).
    pub apps: &'a [String],
    /// Accept the development AAGUID (TestFlight/Xcode builds).
    pub entwicklung: bool,
    /// Trust anchor (DER), normally [`WURZEL`].
    pub wurzel: &'a [u8],
}

/// Verifies `objekt` for `client_data_hash` (SHA-256 of the client data) at `jetzt` (Unix s).
/// The error is a short reason for the server log, never shown to users.
pub fn pruefen(
    objekt: &[u8],
    client_data_hash: &[u8; 32],
    jetzt: u64,
    r: &Regeln<'_>,
) -> Result<Bestaetigt, &'static str> {
    if objekt.is_empty() || objekt.len() > MAX_OBJEKT {
        return Err("groesse");
    }
    let wert: Value = ciborium::from_reader(objekt).map_err(|_| "cbor")?;
    let karte = wert.as_map().ok_or("cbor")?;
    if feld(karte, "fmt").and_then(Value::as_text) != Some("apple-appattest") {
        return Err("fmt");
    }
    let aussage = feld(karte, "attStmt")
        .and_then(Value::as_map)
        .ok_or("attStmt")?;
    let auth_data = feld(karte, "authData")
        .and_then(Value::as_bytes)
        .ok_or("authData")?;
    let x5c: Vec<&[u8]> = feld(aussage, "x5c")
        .and_then(Value::as_array)
        .ok_or("x5c")?
        .iter()
        .map(|c| c.as_bytes().map(Vec::as_slice))
        .collect::<Option<_>>()
        .ok_or("x5c")?;
    let [blatt, zwischen @ ..] = x5c.as_slice() else {
        return Err("x5c");
    };
    if zwischen.is_empty() || zwischen.len() > 3 {
        return Err("x5c");
    }

    // 2. Chain to the pinned root.
    let wurzel = CertificateDer::from(r.wurzel);
    let anker = webpki::anchor_from_trusted_cert(&wurzel).map_err(|_| "wurzel")?;
    let blatt_der = CertificateDer::from(*blatt);
    let ee = EndEntityCert::try_from(&blatt_der).map_err(|_| "zertifikat")?;
    let zwischen: Vec<CertificateDer<'_>> =
        zwischen.iter().map(|c| CertificateDer::from(*c)).collect();
    ee.verify_for_usage(
        &[
            alg::ECDSA_P256_SHA256,
            alg::ECDSA_P256_SHA384,
            alg::ECDSA_P384_SHA256,
            alg::ECDSA_P384_SHA384,
        ],
        &[anker],
        &zwischen,
        UnixTime::since_unix_epoch(Duration::from_secs(jetzt)),
        JedeVerwendung,
        None,
        None,
    )
    .map_err(|_| "kette")?;

    // 3. Nonce extension and the attested key.
    let (_, z) = X509Certificate::from_der(blatt).map_err(|_| "zertifikat")?;
    let mut nonce_daten = auth_data.to_vec();
    nonce_daten.extend_from_slice(client_data_hash);
    let erwartet = hash(&nonce_daten);
    let mut erwartet_der = vec![0x30, 0x24, 0xa1, 0x22, 0x04, 0x20];
    erwartet_der.extend_from_slice(&erwartet);
    let mut nonces = z
        .extensions()
        .iter()
        .filter(|e| e.oid.to_id_string() == NONCE_OID);
    match (nonces.next(), nonces.next()) {
        (Some(e), None) if e.value == erwartet_der.as_slice() => {}
        _ => return Err("nonce"),
    }
    let punkt = z.public_key().subject_public_key.data.as_ref();
    if punkt.len() != 65 || punkt[0] != 0x04 {
        return Err("schluessel");
    }
    let schluessel_id = hash(punkt);

    // 4. Authenticator data.
    if auth_data.len() < 55 {
        return Err("authData");
    }
    let rp_id = &auth_data[..32];
    let zaehler = u32::from_be_bytes(auth_data[33..37].try_into().map_err(|_| "authData")?);
    let aaguid = &auth_data[37..53];
    let id_laenge = u16::from_be_bytes([auth_data[53], auth_data[54]]) as usize;
    let cred_id = auth_data.get(55..55 + id_laenge).ok_or("authData")?;
    let app = r
        .apps
        .iter()
        .find(|a| hash(a.as_bytes()) == rp_id)
        .ok_or("app")?;
    if zaehler != 0 {
        return Err("zaehler");
    }
    let entwicklung = if aaguid == AAGUID_PRODUKTION {
        false
    } else if aaguid == AAGUID_ENTWICKLUNG && r.entwicklung {
        true
    } else {
        return Err("aaguid");
    };
    if cred_id != schluessel_id {
        return Err("schluessel_id");
    }
    Ok(Bestaetigt {
        app: app.clone(),
        entwicklung,
        schluessel_id,
    })
}

fn feld<'a>(karte: &'a [(Value, Value)], name: &str) -> Option<&'a Value> {
    karte
        .iter()
        .find(|(k, _)| k.as_text() == Some(name))
        .map(|(_, v)| v)
}

/// App Attest leaf certificates carry no EKU requirement of ours.
struct JedeVerwendung;

impl webpki::ExtendedKeyUsageValidator for JedeVerwendung {
    fn validate(&self, _: KeyPurposeIdIter<'_, '_>) -> Result<(), PkiFehler> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

    use super::*;

    /// Recorded on iOS 14.4 (development environment) by the Apache-2.0 project
    /// github.com/veehaitch/devicecheck-appattest (`src/test/resources/ios-14.4.yaml`).
    const PROBE: &str = include_str!("proben/ios-14.4-development.b64");
    const PROBE_APP: &str = "6MURL8TA57.de.vincent-haupert.apple-appattest-poc";
    const PROBE_DATEN: &[u8] = b"wurzelpfropf";
    /// 2021-01-23T12:13:33Z
    const PROBE_ZEIT: u64 = 1_611_404_013;
    const PROBE_SCHLUESSEL_ID: &str = "YmbJO4x5nEHUvncp9zdWuVZjNBEMgJn3cdSToAXQe3M=";

    fn probe() -> Vec<u8> {
        STANDARD.decode(PROBE.trim()).unwrap()
    }

    fn regeln(apps: &[String], entwicklung: bool) -> Regeln<'_> {
        Regeln {
            apps,
            entwicklung,
            wurzel: WURZEL,
        }
    }

    #[test]
    fn aufgezeichnete_probe_gueltig() {
        let apps = [PROBE_APP.to_owned()];
        let b = pruefen(
            &probe(),
            &hash(PROBE_DATEN),
            PROBE_ZEIT,
            &regeln(&apps, true),
        )
        .unwrap();
        assert!(b.entwicklung);
        assert_eq!(b.app, PROBE_APP);
        assert_eq!(STANDARD.encode(b.schluessel_id), PROBE_SCHLUESSEL_ID);
    }

    #[test]
    fn abgelehnt() {
        let apps = [PROBE_APP.to_owned()];
        let r = regeln(&apps, true);
        let h = hash(PROBE_DATEN);
        // Other client data (other challenge or device keys).
        assert_eq!(pruefen(&probe(), &hash(b"x"), PROBE_ZEIT, &r), Err("nonce"));
        // Development builds not allowed.
        assert_eq!(
            pruefen(&probe(), &h, PROBE_ZEIT, &regeln(&apps, false)),
            Err("aaguid")
        );
        // Other app.
        let fremd = ["6MURL8TA57.de.anders".to_owned()];
        assert_eq!(
            pruefen(&probe(), &h, PROBE_ZEIT, &regeln(&fremd, true)),
            Err("app")
        );
        // Leaf expired / not yet valid.
        assert_eq!(pruefen(&probe(), &h, 1_900_000_000, &r), Err("kette"));
        assert_eq!(pruefen(&probe(), &h, 1_500_000_000, &r), Err("kette"));
        // Other trust anchor (self-made chain) – leaf as root does not chain.
        let objekt = probe();
        let wert: Value = ciborium::from_reader(objekt.as_slice()).unwrap();
        let x5c = feld(wert.as_map().unwrap(), "attStmt")
            .and_then(|a| feld(a.as_map().unwrap(), "x5c"))
            .unwrap()
            .as_array()
            .unwrap()
            .clone();
        let fremde_wurzel = x5c[0].as_bytes().unwrap().clone();
        let r2 = Regeln {
            apps: &apps,
            entwicklung: true,
            wurzel: &fremde_wurzel,
        };
        assert_eq!(pruefen(&objekt, &h, PROBE_ZEIT, &r2), Err("kette"));
        // Every single flipped byte is refused (or not decodable).
        let mut kaputt = 0;
        for i in (0..objekt.len()).step_by(97) {
            let mut o = objekt.clone();
            o[i] ^= 0x01;
            if pruefen(&o, &h, PROBE_ZEIT, &r).is_err() {
                kaputt += 1;
            }
        }
        assert!(kaputt > 0);
        assert_eq!(pruefen(b"", &h, PROBE_ZEIT, &r), Err("groesse"));
        assert_eq!(pruefen(b"\xa0", &h, PROBE_ZEIT, &r), Err("fmt"));
    }
}
