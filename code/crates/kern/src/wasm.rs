//! wasm-bindgen API (runs in a Web Worker, see `web/src/kern/worker.ts`). Bytes in and out
//! as `Uint8Array`; results with several fields as plain objects (structured-cloneable).
//! Secret inputs are zeroised after use; secret outputs (state export, token, Argon2id key)
//! necessarily leave wasm memory and are the caller's responsibility.

use js_sys::{Array, Object, Reflect, Uint8Array};
use wasm_bindgen::prelude::*;
use zeroize::Zeroize;

use crate::fehler::Fehler;
use crate::gruppe::{Ausgang, Eingang};
use crate::nachricht::Empfangen;
use crate::sitzung::{self, Sitzung};
use crate::umschlag::Art;

fn f(e: Fehler) -> JsError {
    JsError::new(&e.to_string())
}

fn b(daten: &[u8]) -> JsValue {
    Uint8Array::from(daten).into()
}

fn obj(felder: &[(&str, JsValue)]) -> JsValue {
    let o = Object::new();
    for (k, v) in felder {
        let _ = Reflect::set(&o, &JsValue::from_str(k), v);
    }
    o.into()
}

fn ausgang(a: Ausgang) -> JsValue {
    obj(&[
        ("commit", b(&a.commit)),
        (
            "welcome",
            a.welcome.as_deref().map(b).unwrap_or(JsValue::NULL),
        ),
        ("epoche", JsValue::from_f64(a.epoche as f64)),
        ("neuerToken", b(&a.neuer_token[..])),
    ])
}

fn fest(daten: &[u8]) -> Result<&[u8; 32], JsError> {
    daten
        .try_into()
        .map_err(|_| JsError::new("expected 32 bytes"))
}

fn mitglied(m: sitzung::Mitglied) -> JsValue {
    obj(&[
        ("index", m.index.into()),
        ("benutzername", m.benutzername.into()),
        ("geraetId", b(&m.geraet_id)),
        ("geraetSchluessel", b(&m.geraet_schluessel)),
        ("identitaet", b(&m.identitaet)),
        ("admin", m.admin.into()),
    ])
}

fn liste(v: &[Vec<u8>]) -> Array {
    v.iter().map(|x| b(x)).collect()
}

/// Session of this device.
#[wasm_bindgen]
pub struct Kern {
    s: Sitzung,
}

#[wasm_bindgen]
impl Kern {
    /// New account `name` with its first device.
    pub fn neu(name: &str) -> Result<Kern, JsError> {
        Ok(Kern {
            s: Sitzung::neu(name).map_err(f)?,
        })
    }

    /// Restores a session from [`Kern::exportieren`]; the input copy is zeroised.
    pub fn laden(mut zustand: Vec<u8>) -> Result<Kern, JsError> {
        let s = Sitzung::importieren(&zustand);
        zustand.zeroize();
        Ok(Kern { s: s.map_err(f)? })
    }

    /// Session of a newly linked device; `k` must have been completed with
    /// [`Kopplung::abschliessen`].
    #[wasm_bindgen(js_name = ausKopplung)]
    pub fn aus_kopplung(k: &mut Kopplung) -> Result<Kern, JsError> {
        let s = k
            .fertig
            .take()
            .ok_or_else(|| JsError::new("linking not completed"))?;
        Ok(Kern { s })
    }

    /// Answer to a new device's linking QR code (envelope for the server channel).
    #[wasm_bindgen(js_name = kopplungVerschliessen)]
    pub fn kopplung_verschliessen(&self, code: &[u8], daten: &[u8]) -> Result<Uint8Array, JsError> {
        let u = self.s.kopplung_verschliessen(code, daten).map_err(f)?;
        Ok(Uint8Array::from(&u[..]))
    }

    /// Complete state (contains secrets; store only encrypted).
    pub fn exportieren(&self) -> Result<Uint8Array, JsError> {
        Ok(Uint8Array::from(&self.s.exportieren().map_err(f)?[..]))
    }

    pub fn benutzername(&self) -> String {
        self.s.benutzername().into()
    }

    #[wasm_bindgen(js_name = geraetId)]
    pub fn geraet_id(&self) -> Uint8Array {
        Uint8Array::from(&self.s.geraet_id()[..])
    }

    pub fn identitaet(&self) -> Result<Uint8Array, JsError> {
        Ok(Uint8Array::from(&self.s.identitaet().map_err(f)?[..]))
    }

    pub fn postfachausweis(&self) -> Result<Uint8Array, JsError> {
        Ok(Uint8Array::from(&self.s.postfachausweis().map_err(f)?[..]))
    }

    /// `{ ed25519, mldsa }`: the public keys the server checks for this device.
    pub fn serverschluessel(&self) -> JsValue {
        let (ed, ml) = self.s.serverschluessel();
        obj(&[("ed25519", b(&ed)), ("mldsa", b(&ml))])
    }

    /// `{ ed25519, mldsa }` signatures over the device-linking message (server `geraete.rs`).
    #[wasm_bindgen(js_name = geraetSignieren)]
    pub fn geraet_signieren(
        &self,
        herausforderung: &[u8],
        postfach: &[u8],
        credential: &[u8],
        ticket: &[u8],
    ) -> Result<JsValue, JsError> {
        let (ed, ml) = self
            .s
            .geraet_signieren(
                fest(herausforderung)?,
                fest(postfach)?,
                credential,
                fest(ticket)?,
            )
            .map_err(f)?;
        Ok(obj(&[("ed25519", b(&ed)), ("mldsa", b(&ml))]))
    }

    /// `{ ed25519, mldsa }` signatures over the server registration message.
    #[wasm_bindgen(js_name = registrierungSignieren)]
    pub fn registrierung_signieren(
        &self,
        herausforderung: &[u8],
        postfach: &[u8],
        credential: &[u8],
    ) -> Result<JsValue, JsError> {
        let (ed, ml) = self
            .s
            .registrierung_signieren(fest(herausforderung)?, fest(postfach)?, credential)
            .map_err(f)?;
        Ok(obj(&[("ed25519", b(&ed)), ("mldsa", b(&ml))]))
    }

    /// `{ ed25519, mldsa }` signatures over the server login message.
    #[wasm_bindgen(js_name = anmeldungSignieren)]
    pub fn anmeldung_signieren(&self, herausforderung: &[u8]) -> Result<JsValue, JsError> {
        let (ed, ml) = self
            .s
            .anmeldung_signieren(fest(herausforderung)?)
            .map_err(f)?;
        Ok(obj(&[("ed25519", b(&ed)), ("mldsa", b(&ml))]))
    }

    pub fn schluesselpakete(&self, anzahl: u32) -> Result<Array, JsError> {
        Ok(liste(&self.s.schluesselpakete(anzahl as usize).map_err(f)?))
    }

    #[wasm_bindgen(js_name = letzteZuflucht)]
    pub fn letzte_zuflucht(&self) -> Result<Uint8Array, JsError> {
        Ok(Uint8Array::from(&self.s.letzte_zuflucht().map_err(f)?[..]))
    }

    pub fn gruppen(&self) -> Array {
        liste(&self.s.gruppen())
    }

    #[wasm_bindgen(js_name = gruppeErstellen)]
    pub fn gruppe_erstellen(&mut self) -> Result<Uint8Array, JsError> {
        Ok(Uint8Array::from(&self.s.gruppe_erstellen().map_err(f)?[..]))
    }

    /// Real group (R-06): name + this account as admin in the group context.
    #[wasm_bindgen(js_name = gruppeErstellenMitName)]
    pub fn gruppe_erstellen_mit_name(&mut self, name: &str) -> Result<Uint8Array, JsError> {
        Ok(Uint8Array::from(
            &self.s.gruppe_erstellen_mit_name(name).map_err(f)?[..],
        ))
    }

    /// Group name, or `undefined` for a 1:1 chat.
    pub fn gruppenname(&mut self, gruppe: &[u8]) -> Result<Option<String>, JsError> {
        self.s.gruppenname(gruppe).map_err(f)
    }

    /// Rename / set admins (accounts of the given leaves). `{ commit, welcome, epoche, neuerToken }`.
    #[wasm_bindgen(js_name = infoSetzen)]
    pub fn info_setzen(
        &mut self,
        gruppe: &[u8],
        name: &str,
        admins: &[u32],
    ) -> Result<JsValue, JsError> {
        Ok(ausgang(
            self.s.info_setzen(gruppe, name, admins).map_err(f)?,
        ))
    }

    /// Remove proposals for all leaves of this account (to deposit, non-commit).
    pub fn verlassen(&mut self, gruppe: &[u8]) -> Result<Array, JsError> {
        Ok(liste(&self.s.verlassen(gruppe).map_err(f)?))
    }

    /// Commit of the stored proposals, or `null`.
    #[wasm_bindgen(js_name = vorschlaegeFestschreiben)]
    pub fn vorschlaege_festschreiben(&mut self, gruppe: &[u8]) -> Result<JsValue, JsError> {
        Ok(self
            .s
            .vorschlaege_festschreiben(gruppe)
            .map_err(f)?
            .map(ausgang)
            .unwrap_or(JsValue::NULL))
    }

    pub fn beitreten(&mut self, welcome: &[u8]) -> Result<Uint8Array, JsError> {
        Ok(Uint8Array::from(&self.s.beitreten(welcome).map_err(f)?[..]))
    }

    /// Deletes a group's local MLS state.
    #[wasm_bindgen(js_name = gruppeLoeschen)]
    pub fn gruppe_loeschen(&mut self, gruppe: &[u8]) -> Result<(), JsError> {
        self.s.gruppe_loeschen(gruppe).map_err(f)
    }

    /// `{ index: 0, benutzername, geraetId, geraetSchluessel, identitaet }` of a validated key package.
    #[wasm_bindgen(js_name = paketInfo)]
    pub fn paket_info(&self, paket: &[u8]) -> Result<JsValue, JsError> {
        Ok(mitglied(self.s.paket_info(paket).map_err(f)?))
    }

    /// Returns `{ commit, welcome, epoche }`; pending until [`Kern::bestaetigt`].
    pub fn hinzufuegen(&mut self, gruppe: &[u8], pakete: Array) -> Result<JsValue, JsError> {
        let p: Vec<Vec<u8>> = pakete
            .iter()
            .map(|v| Uint8Array::new(&v).to_vec())
            .collect();
        let r: Vec<&[u8]> = p.iter().map(Vec::as_slice).collect();
        Ok(ausgang(self.s.hinzufuegen(gruppe, &r).map_err(f)?))
    }

    pub fn entfernen(&mut self, gruppe: &[u8], leaves: &[u32]) -> Result<JsValue, JsError> {
        Ok(ausgang(self.s.entfernen(gruppe, leaves).map_err(f)?))
    }

    pub fn aktualisieren(&mut self, gruppe: &[u8]) -> Result<JsValue, JsError> {
        Ok(ausgang(self.s.aktualisieren(gruppe).map_err(f)?))
    }

    pub fn bestaetigt(&mut self, gruppe: &[u8]) -> Result<(), JsError> {
        self.s.bestaetigt(gruppe).map_err(f)
    }

    pub fn verworfen(&mut self, gruppe: &[u8]) -> Result<(), JsError> {
        self.s.verworfen(gruppe).map_err(f)
    }

    pub fn epoche(&mut self, gruppe: &[u8]) -> Result<f64, JsError> {
        Ok(self.s.epoche(gruppe).map_err(f)? as f64)
    }

    pub fn senden(&mut self, gruppe: &[u8], mut daten: Vec<u8>) -> Result<Uint8Array, JsError> {
        let r = self.s.senden(gruppe, &daten);
        daten.zeroize();
        Ok(Uint8Array::from(&r.map_err(f)?[..]))
    }

    /// `{ art: "nachricht", daten, absender }` | `{ art: "vorschlag" }` |
    /// `{ art: "commit", epoche, entfernt }`.
    pub fn empfangen(&mut self, gruppe: &[u8], bytes: &[u8]) -> Result<JsValue, JsError> {
        Ok(match self.s.empfangen(gruppe, bytes).map_err(f)? {
            Empfangen::Nachricht { daten, absender } => obj(&[
                ("art", "nachricht".into()),
                ("daten", b(&daten)),
                ("absender", absender.into()),
            ]),
            Empfangen::Gruppe(Eingang::Vorschlag) => obj(&[("art", "vorschlag".into())]),
            Empfangen::Gruppe(Eingang::Commit { epoche, entfernt }) => obj(&[
                ("art", "commit".into()),
                ("epoche", JsValue::from_f64(epoche as f64)),
                ("entfernt", entfernt.into()),
            ]),
            Empfangen::Gruppe(Eingang::Anwendung { .. }) => {
                return Err(JsError::new("unexpected application message"));
            }
        })
    }

    /// `[{ index, benutzername, geraetId, geraetSchluessel, identitaet }]`.
    pub fn mitglieder(&mut self, gruppe: &[u8]) -> Result<Array, JsError> {
        Ok(self
            .s
            .mitglieder(gruppe)
            .map_err(f)?
            .into_iter()
            .map(mitglied)
            .collect())
    }

    /// `{ epoche, id, token, tokenHash }` of the current epoch.
    pub fn postfach(&mut self, gruppe: &[u8]) -> Result<JsValue, JsError> {
        let p = self.s.postfach(gruppe).map_err(f)?;
        Ok(obj(&[
            ("epoche", JsValue::from_f64(p.epoche as f64)),
            ("id", b(&p.id)),
            ("token", b(&p.token[..])),
            ("tokenHash", b(&p.token_hash)),
        ]))
    }

    /// Envelope to a contact device; `art`: 1 = Welcome, 2 = contact request.
    pub fn verschliessen(
        &self,
        ausweis: &[u8],
        identitaet: &[u8],
        art: u8,
        nutzlast: &[u8],
    ) -> Result<Uint8Array, JsError> {
        let art = Art::try_from(art).map_err(f)?;
        if art == Art::Kopplung {
            return Err(JsError::new(
                "linking envelopes only via kopplungVerschliessen",
            ));
        }
        let u = self.s.verschliessen(ausweis, identitaet, art, nutzlast);
        Ok(Uint8Array::from(&u.map_err(f)?[..]))
    }

    /// MLS device id (16 bytes) of an own device's inbox certificate (BA-09).
    #[wasm_bindgen(js_name = ausweisGeraet)]
    pub fn ausweis_geraet(&self, ausweis: &[u8]) -> Result<Uint8Array, JsError> {
        Ok(Uint8Array::from(
            &self.s.ausweis_geraet(ausweis).map_err(f)?[..],
        ))
    }

    /// `{ art, nutzlast }`.
    pub fn oeffnen(&self, umschlag: &[u8]) -> Result<JsValue, JsError> {
        let (art, n) = self.s.oeffnen(umschlag).map_err(f)?;
        Ok(obj(&[("art", (art as u8).into()), ("nutzlast", b(&n))]))
    }

    /// `{ ziffern, bloecke, qr }`.
    pub fn sicherheitsnummer(&self, fremd: &[u8]) -> Result<JsValue, JsError> {
        let n = self.s.sicherheitsnummer(fremd).map_err(f)?;
        let bloecke: Array = n.bloecke().into_iter().map(JsValue::from_str).collect();
        Ok(obj(&[
            ("ziffern", n.ziffern.as_str().into()),
            ("bloecke", bloecke.into()),
            ("qr", b(&n.qr)),
        ]))
    }
}

/// Pending device link on the new device (BA-09).
#[wasm_bindgen]
pub struct Kopplung {
    k: Option<crate::kopplung::Kopplung>,
    fertig: Option<Sitzung>,
}

#[wasm_bindgen]
impl Kopplung {
    pub fn neu() -> Result<Kopplung, JsError> {
        Ok(Kopplung {
            k: Some(crate::kopplung::Kopplung::neu().map_err(f)?),
            fertig: None,
        })
    }

    /// `{ code, kanal }`: QR payload and the 16-byte server channel id.
    pub fn code(&self) -> Result<JsValue, JsError> {
        let k = self
            .k
            .as_ref()
            .ok_or_else(|| JsError::new("linking used"))?;
        Ok(obj(&[
            ("code", b(&k.code().map_err(f)?)),
            ("kanal", b(&k.kanal())),
        ]))
    }

    /// Opens the package (single use); returns the sync snapshot. Then [`Kern::aus_kopplung`].
    pub fn abschliessen(&mut self, umschlag: &[u8]) -> Result<Uint8Array, JsError> {
        let k = self.k.take().ok_or_else(|| JsError::new("linking used"))?;
        let (s, daten) = k.abschliessen(umschlag).map_err(f)?;
        self.fertig = Some(s);
        Ok(Uint8Array::from(&daten[..]))
    }
}

/// Self-test of the crypto core (start page).
#[wasm_bindgen]
pub fn selbsttest() -> Result<String, JsError> {
    sitzung::selbsttest().map_err(f)
}

/// Argon2id key (32 bytes) for the local store (BA-05); the password copy is zeroised.
#[wasm_bindgen]
pub fn argon2id(
    mut passwort: Vec<u8>,
    salz: &[u8],
    speicher_kib: u32,
    durchlaeufe: u32,
) -> Result<Uint8Array, JsError> {
    let k = crate::passwort::argon2id(&passwort, salz, speicher_kib, durchlaeufe);
    passwort.zeroize();
    Ok(Uint8Array::from(&k.map_err(f)?[..]))
}

/// New release key (64-byte secret; BA-10, used by `werkzeuge/release.mjs` only).
#[wasm_bindgen(js_name = releaseNeu)]
pub fn release_neu() -> Result<Uint8Array, JsError> {
    Ok(Uint8Array::from(&crate::release::neu().map_err(f)?[..]))
}

/// Public key of a release key; the secret copy is zeroised.
#[wasm_bindgen(js_name = releaseOeffentlich)]
pub fn release_oeffentlich(mut geheim: Vec<u8>) -> Result<Uint8Array, JsError> {
    let r = crate::release::oeffentlich(&geheim);
    geheim.zeroize();
    Ok(Uint8Array::from(&r.map_err(f)?[..]))
}

/// Hybrid release signature over a manifest; the secret copy is zeroised.
#[wasm_bindgen(js_name = releaseSignieren)]
pub fn release_signieren(mut geheim: Vec<u8>, manifest: &[u8]) -> Result<Uint8Array, JsError> {
    let r = crate::release::signieren(&geheim, manifest);
    geheim.zeroize();
    Ok(Uint8Array::from(&r.map_err(f)?[..]))
}

/// `true` only if both halves of a release signature verify (service worker).
#[wasm_bindgen(js_name = releasePruefen)]
pub fn release_pruefen(oeffentlich: &[u8], manifest: &[u8], signatur: &[u8]) -> bool {
    crate::release::pruefen(oeffentlich, manifest, signatur).is_ok()
}
