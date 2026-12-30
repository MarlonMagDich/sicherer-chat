//! Images and files (port of `web/src/lib/dateien.ts`; R-07, D-04): encrypted on the client, the
//! server stores only padded ciphertext and never sees names, types or previews.
//!
//! Blob v1: plaintext frame `u32 BE length ‖ content ‖ 0x00…` padded to a multiple of 256 KiB,
//! split into 256 KiB chunks; chunk i = AES-256-GCM(key, nonce = 0x00000000 ‖ u64 BE i,
//! aad = "sicherer-chat/datei/v1" ‖ u32 BE i ‖ u8 last). The key is 32 random bytes per file.
//! Key, SHA-256 of the whole blob, name, type, size and an optional sender-made thumbnail travel
//! inside the MLS message (`art: "datei"`); the hash is checked before decrypting, GCM
//! authenticates every chunk, the last-flag prevents truncation. Upload for `erwartet` = the
//! group's other devices; each verified download is acknowledged (`server/src/dateien.rs`), the
//! server deletes the blob after the last one or after 4 days. Decrypted copies live only in the
//! encrypted store (`datei:<group>:<message>`), never in plain files.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Digest;
use zeroize::Zeroizing;

use crate::Klient;
use crate::api::{aus_b64, b64, feld};
use crate::fehler::{Ergebnis, KlientFehler};
use crate::konto::url_teil;
use crate::nachrichten::inhalt::{Chat, datei_name};
use crate::nachrichten::{Lauf, chat_laden, chat_sichern};
use crate::netz::Methode;

pub const STUECK: usize = 256 * 1024;
const TAG: usize = 16;
const KONTEXT: &[u8] = b"sicherer-chat/datei/v1";

/// Largest file a user may send: 25 MB (D-04).
pub const MAX_DATEI: u64 = 25 * 1024 * 1024;
pub const MAX_VORSCHAU: usize = 12_000;
pub const MAX_DATEINAME: usize = 200;
/// Longest voice message: 5 minutes (R-36).
pub const MAX_SPRACHE_S: u32 = 300;

/// File reference inside a message (wire names as in the web client).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dateiinfo {
    /// Server capability (base64url, 32 bytes).
    #[serde(rename = "ref")]
    pub verweis: String,
    /// AES-256 key (base64url).
    pub schluessel: String,
    /// SHA-256 of the blob (base64url).
    pub hash: String,
    pub name: String,
    /// MIME type as reported by the sender.
    pub typ: String,
    /// Content size in bytes.
    pub groesse: u64,
    /// Optional data URL (image/jpeg or image/webp) made by the sender.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vorschau: Option<String>,
    /// Voice message length in seconds (1…[`MAX_SPRACHE_S`], AE-21); `None` for other files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dauer: Option<u32>,
}

fn vorschau_gueltig(v: &str) -> bool {
    let Some(rest) = v
        .strip_prefix("data:image/jpeg;base64,")
        .or_else(|| v.strip_prefix("data:image/webp;base64,"))
    else {
        return false;
    };
    v.len() <= MAX_VORSCHAU
        && !rest.is_empty()
        && rest
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b))
}

fn fehler(text: &str) -> KlientFehler {
    KlientFehler::eingabe(text)
}

/// German size text, e.g. „2,4 MB“.
pub fn groesse_text(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    if n < 1024 * 1024 {
        return format!("{} KB", (n as f64 / 1024.0).round() as u64);
    }
    format!("{:.1} MB", n as f64 / (1024.0 * 1024.0)).replace('.', ",")
}

/// Refuses files above 25 MB and empty ones with a German message.
pub fn groesse_pruefen(groesse: u64) -> Ergebnis<()> {
    if groesse > MAX_DATEI {
        return Err(fehler(&format!(
            "Die Datei ist zu groß ({}). Erlaubt sind höchstens 25 MB.",
            groesse_text(groesse)
        )));
    }
    if groesse == 0 {
        return Err(fehler("Die Datei ist leer."));
    }
    Ok(())
}

/// Most attachments in one send (multi-select, AE-21).
pub const MAX_ANHAENGE: usize = 20;

/// One send of several attachments (AE-21): each one valid, at most [`MAX_ANHAENGE`], and
/// together at most 25 MB ([`MAX_DATEI`]).
pub fn gesamt_pruefen(groessen: &[u64]) -> Ergebnis<()> {
    if groessen.is_empty() {
        return Err(fehler("Es ist nichts ausgewählt."));
    }
    if groessen.len() > MAX_ANHAENGE {
        return Err(fehler(&format!(
            "Es sind {} Anhänge ausgewählt. Erlaubt sind höchstens {MAX_ANHAENGE} pro Sendung.",
            groessen.len()
        )));
    }
    for g in groessen {
        groesse_pruefen(*g)?;
    }
    let summe = groessen.iter().fold(0u64, |a, g| a.saturating_add(*g));
    if groessen.len() > 1 && summe > MAX_DATEI {
        return Err(fehler(&format!(
            "Die Auswahl ist zusammen zu groß ({}). Erlaubt sind höchstens 25 MB pro Sendung.",
            groesse_text(summe)
        )));
    }
    Ok(())
}

/// [`gesamt_pruefen`] for the apps (preview before reading/sending): `None` = may be sent,
/// else the German reason.
#[uniffi::export]
pub fn anhaenge_pruefen(groessen: Vec<u64>) -> Option<String> {
    gesamt_pruefen(&groessen).err().map(|f| f.to_string())
}

fn nonce(i: usize) -> [u8; 12] {
    let mut n = [0u8; 12];
    n[4..].copy_from_slice(&(i as u64).to_be_bytes());
    n
}

fn aad(i: usize, letztes: bool) -> Vec<u8> {
    [KONTEXT, &(i as u32).to_be_bytes(), &[u8::from(letztes)]].concat()
}

/// Encrypted blob with its key and hash.
pub struct Verschluesselt {
    pub blob: Vec<u8>,
    pub schluessel: Zeroizing<[u8; 32]>,
    pub hash: [u8; 32],
}

/// Encrypts content into a blob.
pub fn verschluesseln(inhalt: &[u8]) -> Ergebnis<Verschluesselt> {
    groesse_pruefen(inhalt.len() as u64)?;
    let mut schluessel = Zeroizing::new([0u8; 32]);
    getrandom::fill(schluessel.as_mut()).map_err(|_| KlientFehler::intern("zufall"))?;
    let k = Aes256Gcm::new((&*schluessel).into());
    let stuecke = (inhalt.len() + 4).div_ceil(STUECK);
    let mut rahmen = Zeroizing::new(vec![0u8; stuecke * STUECK]);
    rahmen[..4].copy_from_slice(&(inhalt.len() as u32).to_be_bytes());
    rahmen[4..4 + inhalt.len()].copy_from_slice(inhalt);
    let mut blob = Vec::with_capacity(stuecke * (STUECK + TAG));
    for i in 0..stuecke {
        let c = k
            .encrypt(
                &Nonce::from(nonce(i)),
                Payload {
                    msg: &rahmen[i * STUECK..(i + 1) * STUECK],
                    aad: &aad(i, i == stuecke - 1),
                },
            )
            .map_err(|_| KlientFehler::intern("aead"))?;
        blob.extend_from_slice(&c);
    }
    let hash = sha2::Sha256::digest(&blob).into();
    Ok(Verschluesselt {
        blob,
        schluessel,
        hash,
    })
}

/// Checks the hash, decrypts every chunk and strips the padding; German error on any mismatch.
pub fn entschluesseln(blob: &[u8], schluessel: &[u8], hash: &[u8]) -> Ergebnis<Vec<u8>> {
    if sha2::Sha256::digest(blob).as_slice() != hash {
        return Err(fehler("Die Datei ist beschädigt oder wurde verändert."));
    }
    let laenge = STUECK + TAG;
    if blob.is_empty() || !blob.len().is_multiple_of(laenge) || schluessel.len() != 32 {
        return Err(fehler("Die Datei ist beschädigt."));
    }
    let stuecke = blob.len() / laenge;
    let s: Zeroizing<[u8; 32]> = Zeroizing::new(schluessel.try_into().expect("32"));
    let k = Aes256Gcm::new((&*s).into());
    let mut rahmen = Zeroizing::new(Vec::with_capacity(stuecke * STUECK));
    for i in 0..stuecke {
        let p = k
            .decrypt(
                &Nonce::from(nonce(i)),
                Payload {
                    msg: &blob[i * laenge..(i + 1) * laenge],
                    aad: &aad(i, i == stuecke - 1),
                },
            )
            .map_err(|_| fehler("Die Datei konnte nicht entschlüsselt werden."))?;
        rahmen.extend_from_slice(&p);
    }
    let n = u32::from_be_bytes(rahmen[..4].try_into().expect("4")) as usize;
    if n + 4 > rahmen.len() || rahmen[4 + n..].iter().any(|x| *x != 0) {
        return Err(fehler("Die Datei ist beschädigt."));
    }
    Ok(rahmen[4..4 + n].to_vec())
}

// ---- send and load ----

/// File to send (from the app).
#[derive(Debug, Clone, uniffi::Record)]
pub struct NeueDatei {
    pub name: String,
    /// MIME type.
    pub typ: String,
    pub inhalt: Vec<u8>,
    /// Optional thumbnail as data URL (`data:image/jpeg;base64,…`, ≤ 12 000 characters).
    pub vorschau: Option<String>,
}

/// Encrypts and uploads a file for every other device of the group; returns its reference.
pub async fn hochladen(l: &mut Lauf<'_>, gruppe: &str, d: &NeueDatei) -> Ergebnis<Dateiinfo> {
    groesse_pruefen(d.inhalt.len() as u64)?;
    let g = aus_b64(gruppe)?;
    let v = verschluesseln(&d.inhalt)?;
    let empfaenger = l.e.kern.mitglieder(&g)?.len().saturating_sub(1).max(1);
    let a = l
        .api
        .mit_binaer(
            l.e,
            Methode::Post,
            &format!("/api/dateien?erwartet={empfaenger}"),
            Some(v.blob),
        )
        .await?;
    let a: Value = serde_json::from_slice(&a).map_err(|_| KlientFehler::server("intern"))?;
    let mut info = Dateiinfo {
        verweis: feld(&a, "datei")?.to_owned(),
        schluessel: b64(v.schluessel.as_ref()),
        hash: b64(&v.hash),
        name: dateiname_sauber(&d.name),
        typ: d.typ.chars().take(100).collect(),
        groesse: d.inhalt.len() as u64,
        vorschau: None,
        dauer: None,
    };
    if info.typ.is_empty() {
        info.typ = "application/octet-stream".into();
    }
    info.vorschau = d.vorschau.clone().filter(|v| vorschau_gueltig(v));
    Ok(info)
}

/// Downloads, checks and decrypts the blob of `info` (no cache).
pub async fn herunterladen(l: &mut Lauf<'_>, c: &Chat, info: &Dateiinfo) -> Ergebnis<Vec<u8>> {
    let pfad = format!(
        "/api/dateien/{}?leser={}",
        url_teil(&info.verweis),
        url_teil(&c.leser)
    );
    let blob = match l.api.mit_binaer(l.e, Methode::Get, &pfad, None).await {
        Err(f) if f.code() == Some("nicht_gefunden") => {
            return Err(fehler(
                "Die Datei ist nicht mehr auf dem Server (abgeholt oder älter als 4 Tage).",
            ));
        }
        r => r?,
    };
    entschluesseln(&blob, &aus_b64(&info.schluessel)?, &aus_b64(&info.hash)?)
}

/// Acknowledges a verified download; the server deletes the blob after all recipients.
pub async fn quittieren(l: &mut Lauf<'_>, c: &mut Chat, id: &str) -> Ergebnis<()> {
    let Some(info) = c
        .nachrichten
        .iter()
        .find(|n| n.id == id)
        .and_then(|n| n.datei.clone())
    else {
        return Ok(());
    };
    l.api
        .mit(
            l.e,
            Methode::Post,
            &format!("/api/dateien/{}/quittung", url_teil(&info.verweis)),
            Some(&json!({ "leser": c.leser })),
        )
        .await?;
    if let Some(n) = c.nachrichten.iter_mut().find(|n| n.id == id) {
        n.quittiert = true;
    }
    chat_sichern(l, c)
}

/// Content of an attached file (R-07): the local copy, or download → hash check → decrypt →
/// local copy (encrypted store) → ack. Never a server-side preview.
pub async fn laden(l: &mut Lauf<'_>, gruppe: &str, id: &str) -> Ergebnis<Vec<u8>> {
    let mut c = chat_laden(l, gruppe)?;
    let Some(n) = c.nachrichten.iter().find(|x| x.id == id).cloned() else {
        return Err(fehler("Die Datei gibt es nicht mehr."));
    };
    let Some(info) = n.datei.clone() else {
        return Err(fehler("Die Datei gibt es nicht mehr."));
    };
    if n.einmal.is_some() {
        return Err(fehler("Einmal-Nachrichten werden mit „Öffnen“ angezeigt."));
    }
    if let Some(lokal) = l.e.tresor.lesen(&datei_name(gruppe, id))? {
        if !n.eigen && !n.quittiert {
            let _ = quittieren(l, &mut c, id).await;
        }
        return Ok(lokal.to_vec());
    }
    let inhalt = herunterladen(l, &c, &info).await?;
    l.e.tresor.schreiben(&datei_name(gruppe, id), &inhalt)?;
    if !n.eigen {
        let _ = quittieren(l, &mut c, id).await;
    }
    Ok(inhalt)
}

/// Validates a file reference from a decrypted message.
pub fn dateiinfo_lesen(o: &Value) -> Option<Dateiinfo> {
    let s = |k: &str, max: usize| {
        o.get(k)
            .and_then(Value::as_str)
            .filter(|x| x.chars().count() <= max)
            .map(str::to_owned)
    };
    let groesse = o.get("groesse")?.as_f64()?;
    if groesse.fract() != 0.0 || groesse <= 0.0 || groesse > MAX_DATEI as f64 {
        return None;
    }
    let info = Dateiinfo {
        verweis: s("ref", 64)?,
        schluessel: s("schluessel", 64)?,
        hash: s("hash", 64)?,
        name: s("name", MAX_DATEINAME)?,
        typ: s("typ", 100)?,
        groesse: groesse as u64,
        vorschau: o
            .get("vorschau")
            .and_then(Value::as_str)
            .filter(|v| vorschau_gueltig(v))
            .map(str::to_owned),
        dauer: o
            .get("dauer")
            .and_then(Value::as_u64)
            .filter(|d| (1..=u64::from(MAX_SPRACHE_S)).contains(d))
            .map(|d| d as u32),
    };
    for x in [&info.verweis, &info.schluessel, &info.hash] {
        if aus_b64(x).ok()?.len() != 32 {
            return None;
        }
    }
    Some(info)
}

/// Safe file name for display and saving: no path parts, no control or invisible format
/// characters (e.g. U+202E that shows „gpj.exe“ as „exe.jpg“, PC-10).
pub fn dateiname_sauber(name: &str) -> String {
    let n: String = name
        .chars()
        .filter(|c| !ist_format(*c))
        .map(|c| {
            if "\\/:*?\"<>|".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let n = n.trim_start_matches('.').trim();
    let n = if n.is_empty() { "datei" } else { n };
    n.chars().take(MAX_DATEINAME).collect()
}

/// Unicode general category Cf (format characters) – the ranges that occur in practice.
pub fn ist_format(c: char) -> bool {
    matches!(c as u32,
        0x00AD | 0x0600..=0x0605 | 0x061C | 0x06DD | 0x070F | 0x0890..=0x0891 | 0x08E2
        | 0x180E | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064 | 0x2066..=0x206F
        | 0xFEFF | 0xFFF9..=0xFFFB | 0x110BD | 0x110CD | 0x13430..=0x1343F
        | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0001 | 0xE0020..=0xE007F)
}

#[uniffi::export(async_runtime = "tokio")]
impl Klient {
    /// Sends an image or file (R-07, ≤ 25 MB) with an optional caption; `einmal` = one-time
    /// view (AE-04, the sender keeps no copy). Encrypted here, uploaded for every other device of
    /// the group, then queued like a text message.
    pub async fn datei_senden(
        &self,
        gruppe: String,
        datei: NeueDatei,
        text: String,
        einmal: bool,
    ) -> Ergebnis<crate::nachrichten::NachrichtAnsicht> {
        let mut v = self
            .dateien_senden(gruppe, vec![datei], text, einmal)
            .await?;
        v.pop().ok_or_else(|| KlientFehler::server("intern"))
    }

    /// Sends several attachments in one go (AE-21: multi-select, ≤ 25 MB together, at most
    /// [`MAX_ANHAENGE`]): one message per attachment in the given order, the caption on the
    /// first one, the same `einmal` flag on all. Nothing is uploaded if the batch is refused.
    pub async fn dateien_senden(
        &self,
        gruppe: String,
        dateien: Vec<NeueDatei>,
        text: String,
        einmal: bool,
    ) -> Ergebnis<Vec<crate::nachrichten::NachrichtAnsicht>> {
        let text = crate::nachrichten::senden::text_pruefen(&text, true)?;
        let groessen: Vec<u64> = dateien.iter().map(|d| d.inhalt.len() as u64).collect();
        gesamt_pruefen(&groessen)?;
        senden_mit(self, gruppe, dateien, None, text, einmal).await
    }

    /// Sends a voice message (R-36): AAC audio (`audio/mp4` or `audio/aac`), 1…300 s, ≤ 25 MB,
    /// encrypted like a file; `einmal` = one-time (deleted after playing on all own devices).
    pub async fn sprachnachricht_senden(
        &self,
        gruppe: String,
        inhalt: Vec<u8>,
        typ: String,
        dauer_s: u32,
        einmal: bool,
    ) -> Ergebnis<crate::nachrichten::NachrichtAnsicht> {
        sprache_pruefen(&typ, dauer_s)?;
        groesse_pruefen(inhalt.len() as u64)?;
        let endung = if typ == "audio/aac" { "aac" } else { "m4a" };
        let d = NeueDatei {
            name: format!("sprachnachricht.{endung}"),
            typ,
            inhalt,
            vorschau: None,
        };
        let mut v = senden_mit(self, gruppe, vec![d], Some(dauer_s), String::new(), einmal).await?;
        v.pop().ok_or_else(|| KlientFehler::server("intern"))
    }

    /// Content of an attached file (local copy, or download, check, decrypt, cache, ack).
    pub async fn datei_laden(&self, gruppe: String, nachricht: String) -> Ergebnis<Vec<u8>> {
        crate::nachrichten::mit_lauf!(self, l, laden(&mut l, &gruppe, &nachricht).await)
    }
}

/// Uploads and queues `dateien` (already checked) as one message each; `dauer` marks voice
/// messages. Caption on the first, the same `einmal` flag on all.
async fn senden_mit(
    k: &Klient,
    gruppe: String,
    dateien: Vec<NeueDatei>,
    dauer: Option<u32>,
    text: String,
    einmal: bool,
) -> Ergebnis<Vec<crate::nachrichten::NachrichtAnsicht>> {
    // FE-13: the background waits for it; at its time limit the upload fails.
    let hochladend = crate::ausgang::Zaehler::neu(&k.uploads);
    let neu = crate::nachrichten::mit_lauf!(k, l, {
        // Inner block so that a failed upload still finishes the run (queued ones are sent).
        let r: Ergebnis<Vec<crate::nachrichten::inhalt::Nachricht>> = async {
            crate::nachrichten::teilnahme::teilnahme(l.e, &gruppe)?;
            let mut neu = Vec::with_capacity(dateien.len());
            for (i, d) in dateien.iter().enumerate() {
                let mut info = hochladen(&mut l, &gruppe, d).await?;
                info.dauer = dauer;
                let t = if i == 0 { text.clone() } else { String::new() };
                let n =
                    crate::nachrichten::senden::einreihen(&mut l, &gruppe, t, Some(info), einmal)?;
                if !einmal {
                    // The sender keeps a local copy (encrypted store).
                    l.e.tresor
                        .schreiben(&datei_name(&gruppe, &n.id), &d.inhalt)?;
                }
                neu.push(n);
            }
            Ok(neu)
        }
        .await;
        let _ = crate::nachrichten::senden::ausgang(&mut l, &gruppe).await;
        r
    })?;
    drop(hochladend);
    // BA-33 R4: a deposit of the background outbox in flight owns the queue and made the
    // drain above skip; wait for it (without the lock) and drain the rest, like `senden`.
    k.nachsenden(&gruppe).await;
    crate::nachrichten::mit_lauf!(k, l, {
        let c = chat_laden(&l, &gruppe)?;
        let jetzt = l.jetzt();
        Ok(neu
            .iter()
            .map(|n| {
                let n = c.nachrichten.iter().find(|x| x.id == n.id).unwrap_or(n);
                crate::nachrichten::ansicht(l.e, &c, n, &[], jetzt)
            })
            .collect())
    })
}

/// Voice message check (R-36): AAC container type and 1…300 s.
pub fn sprache_pruefen(typ: &str, dauer_s: u32) -> Ergebnis<()> {
    if typ != "audio/mp4" && typ != "audio/aac" {
        return Err(fehler("Die Sprachnachricht hat ein unbekanntes Format."));
    }
    if dauer_s == 0 {
        return Err(fehler("Die Sprachnachricht ist zu kurz."));
    }
    if dauer_s > MAX_SPRACHE_S {
        return Err(fehler(
            "Sprachnachrichten dürfen höchstens 5 Minuten lang sein.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::b64;
    use serde_json::json;

    #[test]
    fn sprache_grenzen() {
        assert!(sprache_pruefen("audio/mp4", 1).is_ok());
        assert!(sprache_pruefen("audio/aac", MAX_SPRACHE_S).is_ok());
        assert_eq!(
            sprache_pruefen("audio/mp4", 301).unwrap_err().to_string(),
            "Sprachnachrichten dürfen höchstens 5 Minuten lang sein."
        );
        assert!(sprache_pruefen("audio/mp4", 0).is_err());
        assert!(sprache_pruefen("video/mp4", 10).is_err());
    }

    #[test]
    fn auswahl_gesamtgroesse() {
        let mb = 1024 * 1024;
        assert!(gesamt_pruefen(&[10 * mb, 10 * mb, 5 * mb]).is_ok());
        assert!(gesamt_pruefen(&[MAX_DATEI]).is_ok());
        let f = gesamt_pruefen(&[10 * mb, 10 * mb, 5 * mb + 1]).unwrap_err();
        assert_eq!(
            f.to_string(),
            "Die Auswahl ist zusammen zu groß (25,0 MB). Erlaubt sind höchstens 25 MB pro Sendung."
        );
        // A single file keeps its own message.
        assert!(
            gesamt_pruefen(&[MAX_DATEI + 1])
                .unwrap_err()
                .to_string()
                .starts_with("Die Datei ist zu groß")
        );
        assert_eq!(
            gesamt_pruefen(&[mb, 0]).unwrap_err().to_string(),
            "Die Datei ist leer."
        );
        assert_eq!(
            gesamt_pruefen(&[]).unwrap_err().to_string(),
            "Es ist nichts ausgewählt."
        );
        assert!(gesamt_pruefen(&[1; MAX_ANHAENGE]).is_ok());
        assert!(gesamt_pruefen(&[1; MAX_ANHAENGE + 1]).is_err());
        assert!(gesamt_pruefen(&[u64::MAX, u64::MAX]).is_err());
        assert_eq!(anhaenge_pruefen(vec![mb, mb]), None);
        assert!(anhaenge_pruefen(vec![20 * mb, 6 * mb]).is_some());
    }

    #[test]
    fn info_und_namen() {
        let k = b64(&[1u8; 32]);
        let i = json!({"ref": k, "schluessel": k, "hash": k, "name": "a.jpg", "typ": "image/jpeg", "groesse": 10, "vorschau": "data:image/jpeg;base64,AAAA"});
        let d = dateiinfo_lesen(&i).unwrap();
        assert_eq!(d.vorschau.as_deref(), Some("data:image/jpeg;base64,AAAA"));
        assert_eq!(serde_json::to_value(&d).unwrap(), i);
        let mut zu_gross = i.clone();
        zu_gross["groesse"] = json!(MAX_DATEI + 1);
        assert!(dateiinfo_lesen(&zu_gross).is_none());
        let mut kurz = i.clone();
        kurz["hash"] = json!(b64(&[1u8; 16]));
        assert!(dateiinfo_lesen(&kurz).is_none());
        let mut svg = i;
        svg["vorschau"] = json!("data:image/svg+xml;base64,AAAA");
        assert!(dateiinfo_lesen(&svg).unwrap().vorschau.is_none());
        assert_eq!(
            dateiname_sauber("../geheim\u{202E}gpj.exe"),
            "_geheimgpj.exe"
        );
        assert_eq!(dateiname_sauber("..."), "datei");
    }

    #[test]
    fn blob_rundreise() {
        let inhalt: Vec<u8> = (0..STUECK + 10).map(|i| i as u8).collect();
        let v = verschluesseln(&inhalt).unwrap();
        assert_eq!(v.blob.len(), 2 * (STUECK + TAG));
        assert_eq!(
            entschluesseln(&v.blob, v.schluessel.as_ref(), &v.hash).unwrap(),
            inhalt
        );
        // Truncation (last chunk dropped, hash adjusted) fails on the last-flag.
        let kurz = &v.blob[..STUECK + TAG];
        let h: [u8; 32] = sha2::Sha256::digest(kurz).into();
        assert!(entschluesseln(kurz, v.schluessel.as_ref(), &h).is_err());
        let mut kaputt = v.blob.clone();
        kaputt[0] ^= 1;
        assert!(entschluesseln(&kaputt, v.schluessel.as_ref(), &v.hash).is_err());
        assert!(verschluesseln(&vec![0u8; MAX_DATEI as usize + 1]).is_err());
        assert!(verschluesseln(&[]).is_err());
        assert_eq!(groesse_text(2_516_582), "2,4 MB");
        assert_eq!(groesse_text(2048), "2 KB");
    }
}
