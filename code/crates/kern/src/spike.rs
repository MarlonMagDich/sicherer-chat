//! Gate spike for D-10: PQXDH session setup and SPQR (Triple Ratchet) round trip.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::FutureExt;
use libsignal_protocol::*;
use rand::TryRngCore as _;
use rand::rngs::OsRng;

/// Evidence of one successful round trip.
#[derive(Debug)]
pub struct Beleg {
    pub nachrichten: usize,
    pub pq_ratchet_bytes: Vec<usize>,
    pub kyber_typ: String,
}

impl Beleg {
    pub fn zusammenfassung(&self) -> String {
        format!(
            "ok: {} messages, PQXDH ({}), SPQR payload bytes per message {:?}",
            self.nachrichten, self.kyber_typ, self.pq_ratchet_bytes
        )
    }
}

fn fehler(e: SignalProtocolError) -> String {
    e.to_string()
}

struct Teilnehmer {
    adresse: ProtocolAddress,
    speicher: InMemSignalProtocolStore,
}

fn teilnehmer(name: &str) -> Result<Teilnehmer, String> {
    let mut rng = OsRng.unwrap_err();
    let identitaet = IdentityKeyPair::generate(&mut rng);
    let speicher = InMemSignalProtocolStore::new(identitaet, 1).map_err(fehler)?;
    Ok(Teilnehmer {
        adresse: ProtocolAddress::new(name.to_owned(), DeviceId::new(1).expect("device id")),
        speicher,
    })
}

async fn buendel(t: &mut Teilnehmer, jetzt: Timestamp) -> Result<PreKeyBundle, String> {
    let mut rng = OsRng.unwrap_err();
    let s = &mut t.speicher;
    let id_paar = s.get_identity_key_pair().await.map_err(fehler)?;
    let pre = KeyPair::generate(&mut rng);
    let signiert = KeyPair::generate(&mut rng);
    let kyber = kem::KeyPair::generate(kem::KeyType::Kyber1024, &mut rng);
    let sig_signiert = id_paar
        .private_key()
        .calculate_signature(&signiert.public_key.serialize(), &mut rng)
        .map_err(|e| e.to_string())?;
    let sig_kyber = id_paar
        .private_key()
        .calculate_signature(&kyber.public_key.serialize(), &mut rng)
        .map_err(|e| e.to_string())?;
    s.save_pre_key(1.into(), &PreKeyRecord::new(1.into(), &pre))
        .await
        .map_err(fehler)?;
    s.save_signed_pre_key(
        1.into(),
        &SignedPreKeyRecord::new(1.into(), jetzt, &signiert, &sig_signiert),
    )
    .await
    .map_err(fehler)?;
    s.save_kyber_pre_key(
        1.into(),
        &KyberPreKeyRecord::new(1.into(), jetzt, &kyber, &sig_kyber),
    )
    .await
    .map_err(fehler)?;
    PreKeyBundle::new(
        s.get_local_registration_id().await.map_err(fehler)?,
        DeviceId::new(1).expect("device id"),
        Some((1.into(), pre.public_key)),
        1.into(),
        signiert.public_key,
        sig_signiert.to_vec(),
        1.into(),
        kyber.public_key.clone(),
        sig_kyber.to_vec(),
        *id_paar.identity_key(),
    )
    .map_err(fehler)
}

async fn senden(
    von: &mut Teilnehmer,
    an: &ProtocolAddress,
    text: &str,
    jetzt: SystemTime,
) -> Result<CiphertextMessage, String> {
    let mut rng = OsRng.unwrap_err();
    message_encrypt(
        text.as_bytes(),
        an,
        &von.adresse,
        &mut von.speicher.session_store,
        &mut von.speicher.identity_store,
        jetzt,
        &mut rng,
    )
    .await
    .map_err(fehler)
}

async fn empfangen(
    bei: &mut Teilnehmer,
    von: &ProtocolAddress,
    nachricht: &CiphertextMessage,
) -> Result<String, String> {
    let mut rng = OsRng.unwrap_err();
    let s = &mut bei.speicher;
    let klar = message_decrypt(
        nachricht,
        von,
        &bei.adresse,
        &mut s.session_store,
        &mut s.identity_store,
        &mut s.pre_key_store,
        &s.signed_pre_key_store,
        &mut s.kyber_pre_key_store,
        &mut rng,
    )
    .await
    .map_err(fehler)?;
    String::from_utf8(klar).map_err(|e| e.to_string())
}

fn pq_bytes(n: &CiphertextMessage) -> Result<usize, String> {
    match n {
        CiphertextMessage::PreKeySignalMessage(m) => Ok(m.message().pq_ratchet().len()),
        CiphertextMessage::SignalMessage(m) => Ok(m.pq_ratchet().len()),
        _ => Err("unexpected message type".into()),
    }
}

/// Alice fetches Bob's bundle (PQXDH with ML-KEM-1024), then three messages
/// alternate so the SPQR ratchet advances in both directions.
pub fn rundlauf(jetzt_ms: u64) -> Result<Beleg, String> {
    async {
        let jetzt = UNIX_EPOCH + Duration::from_millis(jetzt_ms);
        let ts = Timestamp::from_epoch_millis(jetzt_ms);
        let mut alice = teilnehmer("alice")?;
        let mut bob = teilnehmer("bob")?;
        let bob_buendel = buendel(&mut bob, ts).await?;
        let kyber_typ = format!(
            "{:?}",
            bob_buendel
                .kyber_pre_key_public()
                .map_err(fehler)?
                .key_type()
        );
        let mut rng = OsRng.unwrap_err();
        process_prekey_bundle(
            &bob.adresse,
            &alice.adresse,
            &mut alice.speicher.session_store,
            &mut alice.speicher.identity_store,
            &bob_buendel,
            jetzt,
            &mut rng,
        )
        .await
        .map_err(fehler)?;

        let mut pq = Vec::new();
        let schritte = [
            ("a", "Hallo Bob"),
            ("b", "Hallo Alice"),
            ("a", "Wie geht's?"),
            ("b", "Gut!"),
        ];
        for (wer, text) in schritte {
            let (von, an) = if wer == "a" {
                (&mut alice, &mut bob)
            } else {
                (&mut bob, &mut alice)
            };
            let an_adr = an.adresse.clone();
            let von_adr = von.adresse.clone();
            let n = senden(von, &an_adr, text, jetzt).await?;
            pq.push(pq_bytes(&n)?);
            let klar = empfangen(an, &von_adr, &n).await?;
            if klar != text {
                return Err(format!("plaintext mismatch: {klar:?}"));
            }
        }
        if pq.contains(&0) {
            return Err(format!("SPQR payload missing: {pq:?}"));
        }
        let version = alice
            .speicher
            .session_store
            .load_session(&bob.adresse)
            .await
            .map_err(fehler)?
            .ok_or("no session")?
            .session_version()
            .map_err(fehler)?;
        if version < 4 {
            return Err(format!("session version {version} < 4 (no PQXDH)"));
        }
        Ok(Beleg {
            nachrichten: schritte.len(),
            pq_ratchet_bytes: pq,
            kyber_typ,
        })
    }
    .now_or_never()
    .ok_or_else(|| "store unexpectedly pending".to_string())?
}
