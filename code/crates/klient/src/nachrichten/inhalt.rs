//! Chat data model and the plaintext format inside MLS application messages (port of
//! `web/src/lib/inhalt.ts`; see `docs/protokoll.md`).
//!
//! Content is UTF-8 JSON, padded by the kern. Version 1 is the web client's format. Version 2
//! (BA-19, AE-04) adds the one-time flag `"einmal": true` on `text`/`datei` and the receipt
//! `{"v":2,"art":"geoeffnet","id","zeit","nachricht"}`; both live only inside the encrypted
//! content, so the server sees no difference. Version 3 (BA-31, AE-21) adds voice messages
//! `{"v":3,"art":"sprache","id","zeit","text":"","datei":{…,"dauer":<s>},"einmal"?}`. A content
//! with a higher version (valid id and time) is kept as a placeholder („neuere App-Version
//! nötig“) instead of being dropped. Chat signals (AE-23) are v2 kinds that older cores drop:
//! `{"art":"gelesen","bis"?,"an"}` and `{"art":"tippt","tippt","an"}` (the latter only over the
//! ephemeral relay).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::dateien::{Dateiinfo, dateiinfo_lesen};
use crate::nachrichten::gruppenzeilen::{Reihe, Systemart};
use crate::selbstloeschen::{Regel, regel_lesen};

/// Highest content version this core understands.
pub const VERSION: u64 = 3;
/// Max characters of one text message (fits the 16 KiB padding bucket).
pub const MAX_TEXT: usize = 4000;
/// Maximum sync items per message.
pub const MAX_ABGLEICH: usize = 5000;
pub const MAX_EIGENE_SEQS: usize = 500;
/// Max characters of a screenshot description (AE-20).
pub const MAX_BESCHREIBUNG: usize = 200;
/// Most per-sender positions one `gelesen` may carry (group size limit with headroom).
pub const MAX_GELESEN_BIS: usize = 256;
/// How far a sender clock may run ahead of the local one for a rule to count (PC-04).
pub const MAX_VORLAUF: u64 = 5 * 60_000;

/// Delivery state of an own message (R-05: delivery = server ack only, no read receipts).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum Zustellung {
    WirdGesendet,
    Gesendet,
    Zugestellt,
}

/// One-time view state of a message (AE-04).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Einmal {
    /// Opened (here, on another own device or – own messages – by a recipient); the content is
    /// gone, only the placeholder stays.
    #[serde(default)]
    pub geoeffnet: bool,
    /// Shown right now (between `einmal_oeffnen` and `einmal_schliessen`); a message left open
    /// by a crash is closed at the next unlock.
    #[serde(default)]
    pub offen: bool,
    /// Own messages: who reported „geöffnet“ (usernames, groups per member).
    #[serde(default)]
    pub geoeffnet_von: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nachricht {
    /// 16 random bytes (base64url), chosen by the sender; duplicates are dropped.
    pub id: String,
    pub eigen: bool,
    pub text: String,
    /// Sender's clock, ms.
    pub zeit: u64,
    /// Local time the message arrived (own: created), ms.
    pub empfangen: u64,
    /// Local time the message was first shown, ms (own messages: at send).
    #[serde(default)]
    pub angesehen: Option<u64>,
    #[serde(default)]
    pub zustand: Option<Zustellung>,
    /// Server sequence number of the own deposit.
    #[serde(default)]
    pub seq: Option<u64>,
    /// Group chats: sender's username (from the co-signed credential, chosen by its account).
    #[serde(default)]
    pub absender: Option<String>,
    /// Group chats: sender's account identity (base64url); the only basis for showing a contact.
    #[serde(default)]
    pub absender_identitaet: Option<String>,
    #[serde(default)]
    pub datei: Option<Dateiinfo>,
    /// Received file: download acknowledged to the server.
    #[serde(default)]
    pub quittiert: bool,
    #[serde(default)]
    pub einmal: Option<Einmal>,
    /// Content of a newer version this core cannot show (placeholder).
    #[serde(default)]
    pub unbekannt: bool,
    /// System line (screenshot notice AE-20, group line AE-29): `text` is the finished German
    /// line.
    #[serde(default)]
    pub system: bool,
    /// Kind of a system line; meaningless for messages.
    #[serde(default)]
    pub systemart: Systemart,
    /// Own message that cannot be sent (chat ended or disturbed, server refused it).
    #[serde(default)]
    pub fehler: bool,
    /// Another member's message whose read receipt this device has queued (AE-23, BA-33 R3).
    #[serde(default)]
    pub gemeldet: bool,
    /// Earliest place (ms) in the history: a message delivered after a group line stays after it
    /// even if its sender's clock is behind. 0 = by `zeit` alone; never shown.
    #[serde(default)]
    pub fruehestens: u64,
}

/// Own commit deposited without a known outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffenerCommit {
    pub daten: String,
    pub epoche: u64,
    pub neuer_token: String,
    /// Welcome envelopes for added devices; sent only after the ack.
    #[serde(default)]
    pub umschlaege: Vec<Umschlagziel>,
}

/// A sealed envelope for a device inbox.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Umschlagziel {
    pub postfach: String,
    pub daten: String,
}

/// Update policy counter (see `epochen.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Updatezaehler {
    /// Time of the own last Update (or chat start), ms.
    pub zeit: u64,
    /// Own messages sent since.
    pub nachrichten: u64,
}

/// Per-chat rule with its origin (last writer wins: later `zeit`, then larger `id`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chatregel {
    pub regel: Option<Regel>,
    pub zeit: u64,
    pub id: String,
}

/// Local record of one chat (`chat:<group id>`, encrypted store).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chat {
    pub gruppe: String,
    /// Random reader id for this group mailbox (acks are counted per device, unlinkable).
    pub leser: String,
    pub nachrichten: Vec<Nachricht>,
    /// Server seqs of own deposits; skipped (but acked) when fetched back.
    pub eigene_seqs: Vec<u64>,
    /// Last activity (ms) for sorting the chat list.
    pub aktivitaet: u64,
    /// The group mailbox is gone (contact deleted the chat, removed from the group).
    #[serde(default)]
    pub beendet: bool,
    pub update: Updatezaehler,
    #[serde(default)]
    pub offener_commit: Option<OffenerCommit>,
    #[serde(default)]
    pub regel: Option<Chatregel>,
    /// Own control messages not yet deposited (wire JSON).
    #[serde(default)]
    pub steuer_ausgang: Vec<Value>,
    /// Group: proposals (a leave) stored in the kern, waiting for a commit.
    #[serde(default)]
    pub vorschlaege: bool,
    /// Welcome envelopes of acked own commits not yet delivered.
    #[serde(default)]
    pub welcome_ausgang: Vec<Umschlagziel>,
    /// A commit the server ordered could not be processed: the members cannot follow the
    /// server any more, nothing is sent in this chat (PB-01).
    #[serde(default)]
    pub gestoert: bool,
    /// Other members' devices reporting screenshot protection off: device id → display name
    /// (AE-20; from `schutzstatus`, last report per device wins).
    #[serde(default)]
    pub ohne_schutz: BTreeMap<String, String>,
    /// Own screenshot protection state last queued in this chat (sent again on change).
    #[serde(default)]
    pub schutz_gesendet: Option<bool>,
    /// Own messages read by the other members (account identity base64url → explicitly
    /// acknowledged message ids, BA-33 R3), only kept while read receipts are on for both
    /// (AE-23). Ids may name messages this device has not received yet (paired devices).
    #[serde(default)]
    pub gelesen_durch: BTreeMap<String, std::collections::BTreeSet<String>>,
    /// Members (account identity) who reported read receipts off.
    #[serde(default)]
    pub quittungen_aus_von: std::collections::BTreeSet<String>,
    /// Members (account identity) whose „Lesebestätigungen“ setting has arrived (any
    /// `gelesen`); the others count as off (BA-33 R3). `None` for chats stored before that,
    /// until the first `gelesen`: a contact counts as on there, a group member only once a
    /// receipt of it is stored.
    #[serde(default)]
    pub quittungen_bekannt: Option<std::collections::BTreeSet<String>>,
    /// `tippt` signals encrypted since this device's last stored message: each one uses a
    /// sender-ratchet generation an offline member never sees (bounded below `MAX_VORAUS`).
    #[serde(default)]
    pub tippt_seit_einwurf: u32,
    /// The deposit last encrypted for the head of the outbox (BA-33 R4): a retry in the same
    /// epoch resends these bytes instead of encrypting again, so an outage does not use up
    /// sender-ratchet generations an offline member would have to skip.
    #[serde(default)]
    pub vorbereitet: Option<Vorbereitet>,
    /// Delivery order for the group lines (AE-29).
    #[serde(default)]
    pub reihe: Reihe,
}

impl Nachricht {
    /// Line about someone added, left or removed (AE-29): no message, counts nowhere as one.
    pub fn ist_gruppenzeile(&self) -> bool {
        self.system && self.systemart == Systemart::Gruppe
    }

    /// Sort key of the history.
    pub fn platz(&self) -> u64 {
        self.zeit.max(self.fruehestens)
    }
}

pub fn chat_name(gruppe: &str) -> String {
    format!("chat:{gruppe}")
}

/// Local cache of a decrypted file (store record), keyed by group and message id (PC-02).
pub fn datei_name(gruppe: &str, nachricht: &str) -> String {
    format!("datei:{gruppe}:{nachricht}")
}

/// Whether an encoded content is a new message for the recipient; everything else (receipts,
/// settings, sync, …) is deposited `still`, so the server sends no push (FE-09).
pub fn meldet(inhalt: &Value) -> bool {
    matches!(
        inhalt.get("art").and_then(Value::as_str),
        Some("text" | "datei" | "sprache")
    )
}

/// Plaintext inside the MLS application message.
#[derive(Debug, Clone, PartialEq)]
pub enum Inhalt {
    Text {
        id: String,
        zeit: u64,
        text: String,
        einmal: bool,
    },
    /// Image or file: key, hash and capability of the encrypted blob, optional caption.
    Datei {
        id: String,
        zeit: u64,
        text: String,
        datei: Dateiinfo,
        einmal: bool,
    },
    /// Per-chat self-destruct rule for both sides; `None` = back to each side's default.
    Regel {
        id: String,
        zeit: u64,
        regel: Option<Regel>,
    },
    /// Own-device sync items, only inside the „Konto-Gruppe“ (`abgleich.rs`).
    Abgleich {
        id: String,
        zeit: u64,
        eintraege: Vec<Value>,
    },
    /// One-time message `nachricht` was opened (v2).
    Geoeffnet {
        id: String,
        zeit: u64,
        nachricht: String,
    },
    /// The sender deletes its own message `nachricht` for everyone (v2, AE-20).
    Loeschen {
        id: String,
        zeit: u64,
        nachricht: String,
    },
    /// The sender took a screenshot of `beschreibung` („Kontaktliste“, „Chat mit …“) (v2, AE-20).
    Bildschirmfoto {
        id: String,
        zeit: u64,
        beschreibung: String,
    },
    /// The sending device's screenshot protection is on/off (v2, AE-20).
    Schutzstatus {
        id: String,
        zeit: u64,
        bildschirmschutz: bool,
    },
    /// Newer content version: shown as a placeholder.
    /// Read receipt (v2, AE-23): `bis` = explicit ids of messages the reader has viewed and not
    /// acknowledged before (BA-33 R3; no ranges, so order and clocks never matter; messages
    /// stored before BA-33 are never acknowledged); `an` = its effective „Lesebestätigungen“
    /// switch. `an: false` comes without `bis` (drop what you know); `an: true` without `bis`
    /// only announces the switch.
    Gelesen {
        id: String,
        zeit: u64,
        bis: Vec<String>,
        an: bool,
    },
    /// Typing start/stop (v2, AE-23): only relayed ephemerally (`tippt` relay request), never
    /// stored; `an` as for `Gelesen`.
    Tippt {
        id: String,
        zeit: u64,
        tippt: bool,
        an: bool,
    },
    Unbekannt {
        id: String,
        zeit: u64,
    },
}

impl Inhalt {
    pub fn id(&self) -> &str {
        match self {
            Self::Text { id, .. }
            | Self::Datei { id, .. }
            | Self::Regel { id, .. }
            | Self::Abgleich { id, .. }
            | Self::Geoeffnet { id, .. }
            | Self::Loeschen { id, .. }
            | Self::Bildschirmfoto { id, .. }
            | Self::Schutzstatus { id, .. }
            | Self::Gelesen { id, .. }
            | Self::Tippt { id, .. }
            | Self::Unbekannt { id, .. } => id,
        }
    }

    /// Wire JSON (v1 unless a v2 feature is used).
    pub fn json(&self) -> Value {
        match self {
            Self::Text {
                id,
                zeit,
                text,
                einmal,
            } => {
                let mut v = json!({"v": 1, "art": "text", "id": id, "zeit": zeit, "text": text});
                if *einmal {
                    v["v"] = json!(2);
                    v["einmal"] = json!(true);
                }
                v
            }
            Self::Datei {
                id,
                zeit,
                text,
                datei,
                einmal,
            } => {
                let mut v = json!({"v": 1, "art": "datei", "id": id, "zeit": zeit, "text": text, "datei": datei});
                if *einmal {
                    v["v"] = json!(2);
                    v["einmal"] = json!(true);
                }
                // Voice message (v3, AE-21): older cores show „Nicht unterstützte Nachricht“.
                if datei.dauer.is_some() {
                    v["v"] = json!(3);
                    v["art"] = json!("sprache");
                }
                v
            }
            Self::Regel { id, zeit, regel } => {
                json!({"v": 1, "art": "regel", "id": id, "zeit": zeit, "regel": regel})
            }
            Self::Abgleich {
                id,
                zeit,
                eintraege,
            } => json!({"v": 1, "art": "abgleich", "id": id, "zeit": zeit, "eintraege": eintraege}),
            Self::Geoeffnet {
                id,
                zeit,
                nachricht,
            } => {
                json!({"v": 2, "art": "geoeffnet", "id": id, "zeit": zeit, "nachricht": nachricht})
            }
            Self::Loeschen {
                id,
                zeit,
                nachricht,
            } => {
                json!({"v": 2, "art": "loeschen", "id": id, "zeit": zeit, "nachricht": nachricht})
            }
            Self::Bildschirmfoto {
                id,
                zeit,
                beschreibung,
            } => {
                json!({"v": 2, "art": "bildschirmfoto", "id": id, "zeit": zeit, "beschreibung": beschreibung})
            }
            Self::Schutzstatus {
                id,
                zeit,
                bildschirmschutz,
            } => {
                json!({"v": 2, "art": "schutzstatus", "id": id, "zeit": zeit, "bildschirmschutz": bildschirmschutz})
            }
            Self::Gelesen { id, zeit, bis, an } => {
                let mut v = json!({"v": 2, "art": "gelesen", "id": id, "zeit": zeit, "an": an});
                if !bis.is_empty() {
                    v["bis"] = json!(bis);
                }
                v
            }
            Self::Tippt {
                id,
                zeit,
                tippt,
                an,
            } => {
                json!({"v": 2, "art": "tippt", "id": id, "zeit": zeit, "tippt": tippt, "an": an})
            }
            Self::Unbekannt { id, zeit } => json!({"v": VERSION + 1, "id": id, "zeit": zeit}),
        }
    }

    pub fn kodieren(&self) -> Vec<u8> {
        self.json().to_string().into_bytes()
    }

    /// Parses and validates a decrypted payload; `None` for anything unknown or malformed.
    pub fn lesen(d: &[u8]) -> Option<Self> {
        let v: Value = serde_json::from_slice(std::str::from_utf8(d).ok()?.as_bytes()).ok()?;
        Self::aus_json(&v)
    }

    pub fn aus_json(o: &Value) -> Option<Self> {
        let version = o.get("v")?.as_u64()?;
        // PC-04: id = 16 random bytes (base64url), sender time a finite non-negative number.
        let id = o.get("id")?.as_str().filter(|i| id_gueltig(i))?.to_owned();
        let zeit = o
            .get("zeit")?
            .as_f64()
            .filter(|z| z.is_finite() && *z >= 0.0)? as u64;
        if version == 0 {
            return None;
        }
        if version > VERSION {
            return Some(Self::Unbekannt { id, zeit });
        }
        let art = o.get("art")?.as_str()?;
        let text = || {
            o.get("text")
                .and_then(Value::as_str)
                .filter(|t| t.encode_utf16().count() <= MAX_TEXT)
                .map(str::to_owned)
        };
        // The one-time flag exists only from v2 on.
        let einmal = version >= 2 && o.get("einmal").and_then(Value::as_bool) == Some(true);
        match art {
            "text" => Some(Self::Text {
                id,
                zeit,
                text: text()?,
                einmal,
            }),
            "datei" => Some(Self::Datei {
                id,
                zeit,
                text: text()?,
                // Only `sprache` carries a length.
                datei: Dateiinfo {
                    dauer: None,
                    ..dateiinfo_lesen(o.get("datei")?)?
                },
                einmal,
            }),
            "sprache" if version >= 3 => {
                let datei = dateiinfo_lesen(o.get("datei")?)?;
                (datei.dauer.is_some() && datei.typ.starts_with("audio/")).then(|| Self::Datei {
                    id,
                    zeit,
                    text: String::new(),
                    datei,
                    einmal,
                })
            }
            "abgleich" => {
                let e = o.get("eintraege")?.as_array()?;
                (e.len() <= MAX_ABGLEICH).then(|| Self::Abgleich {
                    id,
                    zeit,
                    eintraege: e.clone(),
                })
            }
            "regel" => match o.get("regel")? {
                Value::Null => Some(Self::Regel {
                    id,
                    zeit,
                    regel: None,
                }),
                r => Some(Self::Regel {
                    id,
                    zeit,
                    regel: Some(regel_lesen(r)?),
                }),
            },
            "geoeffnet" if version >= 2 => {
                let n = o.get("nachricht")?.as_str().filter(|i| id_gueltig(i))?;
                Some(Self::Geoeffnet {
                    id,
                    zeit,
                    nachricht: n.to_owned(),
                })
            }
            // Unknown `art` within a known version is dropped by older cores (rollback-safe).
            "loeschen" if version >= 2 => {
                let n = o.get("nachricht")?.as_str().filter(|i| id_gueltig(i))?;
                Some(Self::Loeschen {
                    id,
                    zeit,
                    nachricht: n.to_owned(),
                })
            }
            "bildschirmfoto" if version >= 2 => {
                let b = o.get("beschreibung")?.as_str()?;
                (b.chars().count() <= MAX_BESCHREIBUNG && !b.chars().any(char::is_control)).then(
                    || Self::Bildschirmfoto {
                        id,
                        zeit,
                        beschreibung: b.to_owned(),
                    },
                )
            }
            "gelesen" if version >= 2 => {
                let an = o.get("an")?.as_bool()?;
                let bis = match o.get("bis") {
                    None | Some(Value::Null) => Vec::new(),
                    Some(Value::Array(a)) if a.len() <= MAX_GELESEN_BIS => a
                        .iter()
                        .map(|b| b.as_str().filter(|i| id_gueltig(i)).map(str::to_owned))
                        .collect::<Option<Vec<_>>>()?,
                    Some(_) => return None,
                };
                // `an: false` never names a position.
                (an || bis.is_empty()).then_some(Self::Gelesen { id, zeit, bis, an })
            }
            "tippt" if version >= 2 => Some(Self::Tippt {
                id,
                zeit,
                tippt: o.get("tippt")?.as_bool()?,
                an: o.get("an")?.as_bool()?,
            }),
            "schutzstatus" if version >= 2 => Some(Self::Schutzstatus {
                id,
                zeit,
                bildschirmschutz: o.get("bildschirmschutz")?.as_bool()?,
            }),
            _ => None,
        }
    }
}

/// Message id: 16 bytes in base64url without padding (22 characters, last one of `AQgw`).
pub fn id_gueltig(i: &str) -> bool {
    let b = i.as_bytes();
    b.len() == 22
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || *c == b'-' || *c == b'_')
        && b"AQgw".contains(&b[21])
}

/// New random message id.
pub fn neue_id() -> crate::Ergebnis<String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|_| crate::KlientFehler::intern("zufall"))?;
    Ok(crate::api::b64(&b))
}

/// Whether a rule time is usable at local time `jetzt` (not too far in the future).
pub fn regelzeit_gueltig(zeit: u64, jetzt: u64) -> bool {
    zeit <= jetzt.saturating_add(MAX_VORLAUF)
}

/// Last writer wins (later time, then larger id); true if the rule changed. A rule more than
/// 5 minutes ahead of the local clock is refused, and a stored one that far ahead no longer
/// blocks newer rules.
pub fn regel_uebernehmen(c: &mut Chat, neu: Chatregel, jetzt: u64) -> bool {
    if !regelzeit_gueltig(neu.zeit, jetzt) {
        return false;
    }
    if let Some(alt) = c
        .regel
        .as_ref()
        .filter(|r| regelzeit_gueltig(r.zeit, jetzt))
        && (alt.zeit > neu.zeit || (alt.zeit == neu.zeit && alt.id >= neu.id))
    {
        return false;
    }
    c.regel = Some(neu);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "AAAAAAAAAAAAAAAAAAAAAA";

    #[test]
    fn formate() {
        let t = Inhalt::Text {
            id: ID.into(),
            zeit: 5,
            text: "hallo".into(),
            einmal: false,
        };
        assert_eq!(
            t.json(),
            json!({"v": 1, "art": "text", "id": ID, "zeit": 5, "text": "hallo"})
        );
        assert_eq!(Inhalt::lesen(&t.kodieren()), Some(t));
        let e = Inhalt::Text {
            id: ID.into(),
            zeit: 5,
            text: "x".into(),
            einmal: true,
        };
        assert_eq!(e.json()["v"], 2);
        assert_eq!(Inhalt::lesen(&e.kodieren()), Some(e));
        // v1 cannot carry the flag.
        let v1 = json!({"v": 1, "art": "text", "id": ID, "zeit": 5, "text": "x", "einmal": true});
        assert!(matches!(
            Inhalt::aus_json(&v1),
            Some(Inhalt::Text { einmal: false, .. })
        ));
        let g = Inhalt::Geoeffnet {
            id: ID.into(),
            zeit: 1,
            nachricht: ID.into(),
        };
        assert_eq!(Inhalt::lesen(&g.kodieren()), Some(g));
        assert_eq!(
            Inhalt::aus_json(&json!({"v": 4, "art": "neu", "id": ID, "zeit": 1})),
            Some(Inhalt::Unbekannt {
                id: ID.into(),
                zeit: 1
            })
        );
        for falsch in [
            json!({"v": 1, "art": "text", "id": "kurz", "zeit": 1, "text": ""}),
            json!({"v": 1, "art": "text", "id": ID, "zeit": -1, "text": ""}),
            json!({"v": 1, "art": "text", "id": ID, "zeit": 1, "text": "x".repeat(4001)}),
            json!({"v": 1, "art": "geoeffnet", "id": ID, "zeit": 1, "nachricht": ID}),
            json!({"v": 1, "art": "regel", "id": ID, "zeit": 1, "regel": {"nachAnsehen": 1, "ungesehen": 1}}),
        ] {
            assert_eq!(Inhalt::aus_json(&falsch), None, "{falsch}");
        }
        assert!(Inhalt::lesen(&[0xff, 0xfe]).is_none());
    }

    #[test]
    fn sprachnachricht_v3() {
        let k = crate::api::b64(&[1u8; 32]);
        let info = json!({"ref": k, "schluessel": k, "hash": k, "name": "sprachnachricht.m4a",
            "typ": "audio/mp4", "groesse": 5000, "dauer": 42});
        let datei = dateiinfo_lesen(&info).unwrap();
        assert_eq!(datei.dauer, Some(42));
        let s = Inhalt::Datei {
            id: ID.into(),
            zeit: 1,
            text: String::new(),
            datei: datei.clone(),
            einmal: true,
        };
        let v = s.json();
        assert_eq!(
            (v["v"].as_u64(), v["art"].as_str(), v["einmal"].as_bool()),
            (Some(3), Some("sprache"), Some(true))
        );
        assert_eq!(v["datei"]["dauer"], json!(42));
        assert_eq!(Inhalt::lesen(&s.kodieren()), Some(s));
        // A plain file never carries a length; `sprache` needs one, audio, and v3.
        let d = Inhalt::aus_json(
            &json!({"v": 1, "art": "datei", "id": ID, "zeit": 1, "text": "", "datei": info}),
        );
        assert!(matches!(
            d,
            Some(Inhalt::Datei {
                datei: Dateiinfo { dauer: None, .. },
                ..
            })
        ));
        let ohne = json!({"ref": k, "schluessel": k, "hash": k, "name": "a", "typ": "audio/mp4", "groesse": 5});
        assert!(
            Inhalt::aus_json(
                &json!({"v": 3, "art": "sprache", "id": ID, "zeit": 1, "datei": ohne})
            )
            .is_none()
        );
        let bild = json!({"ref": k, "schluessel": k, "hash": k, "name": "a", "typ": "image/jpeg", "groesse": 5, "dauer": 3});
        assert!(
            Inhalt::aus_json(
                &json!({"v": 3, "art": "sprache", "id": ID, "zeit": 1, "datei": bild})
            )
            .is_none()
        );
        assert!(
            Inhalt::aus_json(
                &json!({"v": 2, "art": "sprache", "id": ID, "zeit": 1, "datei": info})
            )
            .is_none()
        );
        // Out-of-range lengths are dropped.
        for d in [0, 301] {
            let i = json!({"ref": k, "schluessel": k, "hash": k, "name": "a", "typ": "audio/mp4", "groesse": 5, "dauer": d});
            assert_eq!(dateiinfo_lesen(&i).unwrap().dauer, None);
        }
    }

    #[test]
    fn regel_letzter_gewinnt() {
        let mut c: Chat = serde_json::from_value(json!({
            "gruppe": "g", "leser": "l", "nachrichten": [], "eigene_seqs": [], "aktivitaet": 0,
            "update": {"zeit": 0, "nachrichten": 0}
        }))
        .unwrap();
        let r = |zeit, id: &str| Chatregel {
            regel: None,
            zeit,
            id: id.into(),
        };
        assert!(regel_uebernehmen(&mut c, r(10, "b"), 100));
        assert!(!regel_uebernehmen(&mut c, r(10, "a"), 100));
        assert!(regel_uebernehmen(&mut c, r(10, "c"), 100));
        assert!(!regel_uebernehmen(
            &mut c,
            r(100 + MAX_VORLAUF + 1, "d"),
            100
        ));
    }
}

/// An encrypted deposit kept for retries (see [`Chat::vorbereitet`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vorbereitet {
    /// The plaintext item it encrypts.
    pub inhalt: Value,
    pub epoche: u64,
    pub einwurf: Value,
    pub tippt_vorher: u32,
}
