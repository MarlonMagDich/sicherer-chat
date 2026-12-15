//! Frame and in-person QR formats.

use super::*;

// ---- frame and QR formats ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rahmenweg {
    Qr = 1,
    Code = 2,
    Name = 3,
    Eigen = 4,
    Gruppe = 5,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rahmen {
    pub weg: Rahmenweg,
    pub geheimnis: Vec<u8>,
    pub welcome: Vec<u8>,
}

pub fn rahmen_kodieren(r: &Rahmen) -> Ergebnis<Vec<u8>> {
    let n = u8::try_from(r.geheimnis.len()).map_err(|_| KlientFehler::intern("geheimnis"))?;
    Ok([&[1, r.weg as u8, n][..], &r.geheimnis, &r.welcome].concat())
}

pub fn rahmen_lesen(d: &[u8]) -> Option<Rahmen> {
    let n = usize::from(*d.get(2)?);
    let weg = match d.get(1)? {
        1 => Rahmenweg::Qr,
        2 => Rahmenweg::Code,
        3 => Rahmenweg::Name,
        4 => Rahmenweg::Eigen,
        5 => Rahmenweg::Gruppe,
        _ => return None,
    };
    if d[0] != 1 || d.len() < 4 + n {
        return None;
    }
    Some(Rahmen {
        weg,
        geheimnis: d[3..3 + n].to_vec(),
        welcome: d[3 + n..].to_vec(),
    })
}

/// In-person contact QR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrKontakt {
    pub name: String,
    pub fingerabdruck: [u8; 16],
    pub geheimnis: [u8; 16],
}

pub fn qr_kodieren(q: &QrKontakt) -> String {
    format!(
        "{QR_PRAEFIX}{}:{}:{}",
        q.name,
        b64(&q.fingerabdruck),
        b64(&q.geheimnis)
    )
}

pub fn qr_lesen(text: &str) -> Option<QrKontakt> {
    let teile: Vec<&str> = text.trim().strip_prefix(QR_PRAEFIX)?.split(':').collect();
    let [name, fp, g] = teile.as_slice() else {
        return None;
    };
    if !crate::passphrase::name_gueltig(name) {
        return None;
    }
    Some(QrKontakt {
        name: (*name).to_owned(),
        fingerabdruck: aus_b64(fp).ok()?.try_into().ok()?,
        geheimnis: aus_b64(g).ok()?.try_into().ok()?,
    })
}

/// QR secret as sent: a trailing 1 marks a QR read from a photo (PC-03, „unverifiziert“).
pub(super) fn qr_geheimnis_senden(g: &[u8], aus_foto: bool) -> Vec<u8> {
    if aus_foto {
        [g, &[1]].concat()
    } else {
        g.to_vec()
    }
}

pub(super) fn qr_geheimnis_lesen(g: &[u8]) -> (&[u8], bool) {
    if g.len() == 17 && g[16] == 1 {
        (&g[..16], true)
    } else {
        (g, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rahmen_und_qr() {
        let r = Rahmen {
            weg: Rahmenweg::Code,
            geheimnis: b"abc".to_vec(),
            welcome: vec![9; 5],
        };
        assert_eq!(rahmen_lesen(&rahmen_kodieren(&r).unwrap()), Some(r));
        assert!(rahmen_lesen(&[2, 1, 0, 0]).is_none());
        assert!(rahmen_lesen(&[1, 9, 0, 0]).is_none());
        assert!(rahmen_lesen(&[1, 1, 5, 0]).is_none());
        let q = QrKontakt {
            name: "anna".into(),
            fingerabdruck: [1; 16],
            geheimnis: [2; 16],
        };
        assert_eq!(qr_lesen(&qr_kodieren(&q)), Some(q));
        assert!(qr_lesen("sicherer-chat:kontakt:1:Anna:AQ:Ag").is_none());
        assert_eq!(
            qr_geheimnis_lesen(&qr_geheimnis_senden(&[5; 16], true)),
            (&[5u8; 16][..], true)
        );
        assert_eq!(
            qr_geheimnis_lesen(&qr_geheimnis_senden(&[5; 16], false)),
            (&[5u8; 16][..], false)
        );
    }
}
