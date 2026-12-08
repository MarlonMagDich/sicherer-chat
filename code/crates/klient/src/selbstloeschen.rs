//! Self-destruct (port of `web/src/lib/selbstloeschen.ts`; R-08, D-02): a received message
//! deletes itself 1 day after it was viewed, or 4 days after it arrived if it is never viewed.
//! The sender's own copy counts as viewed at send. Default in the settings, per-chat override
//! (control message `art: "regel"`). The core sweeps after unlock and every minute; deleted
//! messages leave the encrypted chat record together with their cached files.

use serde::{Deserialize, Serialize};

const STUNDE: u64 = 3_600_000;
/// Allowed range for both values (1 hour … 30 days).
pub const MIN_MS: u64 = STUNDE;
pub const MAX_MS: u64 = 30 * 24 * STUNDE;
/// Sweep interval.
pub const FEGEN_MS: u64 = 60_000;

/// Lifetimes in ms (wire names as in the web client: `nachAnsehen`, `ungesehen`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct Regel {
    /// Lifetime after viewing.
    #[serde(rename = "nachAnsehen")]
    pub nach_ansehen: u64,
    /// Lifetime if never viewed (from arrival).
    pub ungesehen: u64,
}

pub const STANDARD_REGEL: Regel = Regel {
    nach_ansehen: 24 * STUNDE,
    ungesehen: 96 * STUNDE,
};

impl Default for Regel {
    fn default() -> Self {
        STANDARD_REGEL
    }
}

pub fn regel_gueltig(r: &Regel) -> bool {
    [r.nach_ansehen, r.ungesehen]
        .iter()
        .all(|v| (MIN_MS..=MAX_MS).contains(v))
}

/// Rule from untrusted JSON (`{nachAnsehen, ungesehen}`, whole numbers in range).
pub fn regel_lesen(v: &serde_json::Value) -> Option<Regel> {
    let zahl = |k: &str| {
        let x = v.get(k)?.as_f64()?;
        (x.fract() == 0.0 && x >= 0.0 && x <= MAX_MS as f64).then_some(x as u64)
    };
    let r = Regel {
        nach_ansehen: zahl("nachAnsehen")?,
        ungesehen: zahl("ungesehen")?,
    };
    regel_gueltig(&r).then_some(r)
}

/// Time (ms) at which a message deletes itself.
pub fn loeschzeit(empfangen: u64, angesehen: Option<u64>, r: &Regel) -> u64 {
    match angesehen {
        Some(a) => a.saturating_add(r.nach_ansehen),
        None => empfangen.saturating_add(r.ungesehen),
    }
}

pub fn abgelaufen(empfangen: u64, angesehen: Option<u64>, r: &Regel, jetzt: u64) -> bool {
    jetzt >= loeschzeit(empfangen, angesehen, r)
}

/// „löscht sich in 3 Std.“ – remaining time, coarse, German.
#[uniffi::export]
pub fn rest_text(ms: u64) -> String {
    if ms <= 60_000 {
        return "löscht sich gleich".into();
    }
    let min = ms.div_ceil(60_000);
    if min < 60 {
        return format!("löscht sich in {min} Min.");
    }
    let std = ms.div_ceil(STUNDE);
    if std < 48 {
        return format!("löscht sich in {std} Std.");
    }
    format!("löscht sich in {} Tagen", ms.div_ceil(24 * STUNDE))
}

/// „1 Tag nach dem Lesen · 4 Tage ungelesen“ for the chat header.
#[uniffi::export]
pub fn regel_text(r: Regel) -> String {
    // No-break space before „·“, so a wrapped line never starts with the separator.
    format!(
        "{} nach dem Lesen\u{a0}· {} ungelesen",
        dauer_text(r.nach_ansehen),
        dauer_text(r.ungesehen)
    )
}

#[uniffi::export]
pub fn dauer_text(ms: u64) -> String {
    let std = (ms as f64 / STUNDE as f64).round() as u64;
    if std.is_multiple_of(24) {
        let t = std / 24;
        return if t == 1 {
            "1 Tag".into()
        } else {
            format!("{t} Tage")
        };
    }
    if std == 1 {
        "1 Stunde".into()
    } else {
        format!("{std} Stunden")
    }
}

/// Choices for „nach dem Lesen“ in the settings and the chat form (ms).
#[uniffi::export]
pub fn regel_wahl_nach_ansehen() -> Vec<u64> {
    [1, 6, 24, 72, 168].map(|h| h * STUNDE).to_vec()
}

/// Choices for „ungelesen“ (ms).
#[uniffi::export]
pub fn regel_wahl_ungesehen() -> Vec<u64> {
    [24, 48, 96, 168, 336, 720].map(|h| h * STUNDE).to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn regeln_und_texte() {
        assert!(regel_gueltig(&STANDARD_REGEL));
        assert!(regel_lesen(&json!({"nachAnsehen": 3_600_000, "ungesehen": 86_400_000})).is_some());
        assert!(regel_lesen(&json!({"nachAnsehen": 1000, "ungesehen": 86_400_000})).is_none());
        assert!(
            regel_lesen(&json!({"nachAnsehen": 3_600_000.5, "ungesehen": 86_400_000})).is_none()
        );
        assert_eq!(loeschzeit(10, None, &STANDARD_REGEL), 10 + 96 * STUNDE);
        assert_eq!(loeschzeit(10, Some(20), &STANDARD_REGEL), 20 + 24 * STUNDE);
        assert!(abgelaufen(0, Some(0), &STANDARD_REGEL, 24 * STUNDE));
        assert!(!abgelaufen(0, Some(0), &STANDARD_REGEL, 24 * STUNDE - 1));
        assert_eq!(rest_text(30_000), "löscht sich gleich");
        assert_eq!(rest_text(5 * 60_000), "löscht sich in 5 Min.");
        assert_eq!(rest_text(3 * STUNDE), "löscht sich in 3 Std.");
        assert_eq!(rest_text(72 * STUNDE), "löscht sich in 3 Tagen");
        assert_eq!(
            regel_text(STANDARD_REGEL),
            "1 Tag nach dem Lesen\u{a0}· 4 Tage ungelesen"
        );
        assert_eq!(dauer_text(6 * STUNDE), "6 Stunden");
        assert_eq!(dauer_text(STUNDE), "1 Stunde");
    }
}
