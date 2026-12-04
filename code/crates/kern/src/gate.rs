//! BA-02 T06 gate: OpenMLS with ciphersuite 0x004E (X-Wing KEM + Ed25519) and an ML-DSA-65
//! co-signature, natively and as wasm32. Three parties, each with an own provider; every
//! message goes through TLS serialisation as on the wire.

use openmls::prelude::{
    tls_codec::{DeserializeBytes as _, Serialize as _},
    *,
};
use openmls_libcrux_crypto::Provider;
use openmls_traits::signatures::{Signer, SignerError};

/// Ciphersuite of the chat (D-19).
pub const SUITE: Ciphersuite = Ciphersuite::MLS_128_MLKEM768X25519_AES256GCM_SHA384_Ed25519;

/// Summary of a successful gate run.
#[derive(Debug)]
pub struct Bericht {
    pub suite: u16,
    pub nachrichten: usize,
    pub epoche: u64,
    pub mitglieder: usize,
    pub mldsa_signatur: usize,
}

impl Bericht {
    pub fn zusammenfassung(&self) -> String {
        format!(
            "ok: suite 0x{:04X}, {} messages, epoch {}, {} members, ML-DSA-65 signature {} bytes",
            self.suite, self.nachrichten, self.epoche, self.mitglieder, self.mldsa_signatur
        )
    }
}

/// Ed25519 leaf signer on top of the libcrux provider.
struct Unterzeichner {
    privat: Vec<u8>,
    krypto: openmls_libcrux_crypto::CryptoProvider,
}

impl Signer for Unterzeichner {
    fn sign(&self, daten: &[u8]) -> Result<Vec<u8>, SignerError> {
        self.krypto
            .sign(SignatureScheme::ED25519, daten, &self.privat)
            .map_err(|_| SignerError::SigningError)
    }

    fn signature_scheme(&self) -> SignatureScheme {
        SignatureScheme::ED25519
    }
}

struct Teilnehmer {
    provider: Provider,
    signer: Unterzeichner,
    credential: CredentialWithKey,
}

fn f<E: core::fmt::Debug>(was: &'static str) -> impl FnOnce(E) -> String {
    move |e| format!("{was}: {e:?}")
}

impl Teilnehmer {
    fn neu(name: &str) -> Result<Self, String> {
        let provider = Provider::new().map_err(f("provider"))?;
        provider.crypto().supports(SUITE).map_err(f("suite"))?;
        let krypto = openmls_libcrux_crypto::CryptoProvider::new().map_err(f("krypto"))?;
        let (privat, oeffentlich) = krypto
            .signature_key_gen(SignatureScheme::ED25519)
            .map_err(f("ed25519 keygen"))?;
        let credential = CredentialWithKey {
            credential: BasicCredential::new(name.as_bytes().to_vec()).into(),
            signature_key: oeffentlich.into(),
        };
        Ok(Self {
            provider,
            signer: Unterzeichner { privat, krypto },
            credential,
        })
    }

    fn key_package(&self) -> Result<KeyPackage, String> {
        KeyPackage::builder()
            .build(SUITE, &self.provider, &self.signer, self.credential.clone())
            .map(|b| b.key_package().clone())
            .map_err(f("key package"))
    }
}

/// Serialise and parse again, as a delivery service would.
fn draht(nachricht: &MlsMessageOut) -> Result<MlsMessageIn, String> {
    let bytes = nachricht.tls_serialize_detached().map_err(f("serialize"))?;
    MlsMessageIn::tls_deserialize_exact_bytes(&bytes).map_err(f("deserialize"))
}

fn beitreten(t: &Teilnehmer, welcome: &MlsMessageOut) -> Result<MlsGroup, String> {
    let welcome = match draht(welcome)?.extract() {
        MlsMessageBodyIn::Welcome(w) => w,
        _ => return Err("expected Welcome".into()),
    };
    let config = MlsGroupJoinConfig::builder()
        .wire_format_policy(PURE_CIPHERTEXT_WIRE_FORMAT_POLICY)
        .use_ratchet_tree_extension(true)
        .build();
    StagedWelcome::new_from_welcome(&t.provider, &config, welcome, None)
        .map_err(f("staged welcome"))?
        .into_group(&t.provider)
        .map_err(f("join"))
}

/// Process a commit from another member and merge it.
fn commit_anwenden(t: &Teilnehmer, g: &mut MlsGroup, n: &MlsMessageOut) -> Result<(), String> {
    let m = draht(n)?
        .try_into_protocol_message()
        .map_err(f("protocol message"))?;
    match g
        .process_message(&t.provider, m)
        .map_err(f("process commit"))?
        .into_content()
    {
        ProcessedMessageContent::StagedCommitMessage(c) => g
            .merge_staged_commit(&t.provider, *c)
            .map_err(f("merge staged")),
        _ => Err("expected commit".into()),
    }
}

/// Send `text` from `(sender, group)` and check every receiver decrypts it.
fn senden(
    von: (&Teilnehmer, &mut MlsGroup),
    an: &mut [(&Teilnehmer, &mut MlsGroup)],
    text: &[u8],
) -> Result<usize, String> {
    let out = von
        .1
        .create_message(&von.0.provider, &von.0.signer, text)
        .map_err(f("encrypt"))?;
    if !matches!(out.body(), MlsMessageBodyOut::PrivateMessage(_)) {
        return Err("application message is not a PrivateMessage".into());
    }
    for (t, g) in an.iter_mut() {
        let m = draht(&out)?
            .try_into_protocol_message()
            .map_err(f("protocol message"))?;
        match g
            .process_message(&t.provider, m)
            .map_err(f("decrypt"))?
            .into_content()
        {
            ProcessedMessageContent::ApplicationMessage(a) => {
                if a.into_bytes() != text {
                    return Err("plaintext mismatch".into());
                }
            }
            _ => return Err("expected application message".into()),
        }
    }
    Ok(an.len())
}

/// ML-DSA-65 sign/verify with libcrux-ml-dsa (co-signature layer, D-19).
fn mldsa65(rand: &impl OpenMlsRand) -> Result<usize, String> {
    use libcrux_ml_dsa::ml_dsa_65 as m;
    let paar = m::generate_key_pair(rand.random_array().map_err(f("rand"))?);
    let kontext = b"sicherer-chat/mitsignatur/v1";
    let text = b"credential: alice/geraet-1";
    let sig = m::sign(
        &paar.signing_key,
        text,
        kontext,
        rand.random_array().map_err(f("rand"))?,
    )
    .map_err(f("ml-dsa sign"))?;
    m::verify(&paar.verification_key, text, kontext, &sig).map_err(f("ml-dsa verify"))?;
    if m::verify(
        &paar.verification_key,
        b"credential: mallory",
        kontext,
        &sig,
    )
    .is_ok()
    {
        return Err("ML-DSA-65 accepted a forged message".into());
    }
    Ok(sig.as_ref().len())
}

/// Runs the full gate scenario.
pub fn rundlauf() -> Result<Bericht, String> {
    let (alice, bob, carol) = (
        Teilnehmer::neu("alice")?,
        Teilnehmer::neu("bob")?,
        Teilnehmer::neu("carol")?,
    );
    let config = MlsGroupCreateConfig::builder()
        .ciphersuite(SUITE)
        .wire_format_policy(PURE_CIPHERTEXT_WIRE_FORMAT_POLICY)
        .use_ratchet_tree_extension(true)
        .build();
    let mut ga = MlsGroup::new(
        &alice.provider,
        &alice.signer,
        &config,
        alice.credential.clone(),
    )
    .map_err(f("create group"))?;
    let mut n = 0;

    // 2 members: Alice adds Bob, messages both ways.
    let (_, welcome, _) = ga
        .add_members(&alice.provider, &alice.signer, &[bob.key_package()?])
        .map_err(f("add bob"))?;
    ga.merge_pending_commit(&alice.provider)
        .map_err(f("merge add bob"))?;
    let mut gb = beitreten(&bob, &welcome)?;
    n += senden((&alice, &mut ga), &mut [(&bob, &mut gb)], b"Hallo Bob")?;
    n += senden((&bob, &mut gb), &mut [(&alice, &mut ga)], b"Hallo Alice")?;

    // 3 members: Bob adds Carol; Alice processes the commit.
    let (commit, welcome, _) = gb
        .add_members(&bob.provider, &bob.signer, &[carol.key_package()?])
        .map_err(f("add carol"))?;
    commit_anwenden(&alice, &mut ga, &commit)?;
    gb.merge_pending_commit(&bob.provider)
        .map_err(f("merge add carol"))?;
    let mut gc = beitreten(&carol, &welcome)?;
    n += senden(
        (&carol, &mut gc),
        &mut [(&alice, &mut ga), (&bob, &mut gb)],
        b"Hallo zusammen",
    )?;

    // Update commit (post-compromise security) by Carol.
    let (commit, welcome, _) = gc
        .self_update(
            &carol.provider,
            &carol.signer,
            LeafNodeParameters::default(),
        )
        .map_err(f("self update"))?
        .into_contents();
    if welcome.is_some() {
        return Err("update produced a Welcome".into());
    }
    commit_anwenden(&alice, &mut ga, &commit)?;
    commit_anwenden(&bob, &mut gb, &commit)?;
    gc.merge_pending_commit(&carol.provider)
        .map_err(f("merge update"))?;
    n += senden(
        (&alice, &mut ga),
        &mut [(&bob, &mut gb), (&carol, &mut gc)],
        b"nach Update",
    )?;

    let epoche = ga.epoch().as_u64();
    if gb.epoch().as_u64() != epoche || gc.epoch().as_u64() != epoche || epoche != 3 {
        return Err(format!("epoch mismatch: {epoche}"));
    }
    if ga.ciphersuite() != SUITE || gc.ciphersuite() != SUITE {
        return Err("wrong ciphersuite".into());
    }
    Ok(Bericht {
        suite: SUITE.into(),
        nachrichten: n,
        epoche,
        mitglieder: ga.members().count(),
        mldsa_signatur: mldsa65(alice.provider.rand())?,
    })
}
