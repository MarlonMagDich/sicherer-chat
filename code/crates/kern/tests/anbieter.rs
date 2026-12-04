//! Provider with exportable state (BA-03 T02).

use kern::identitaet::{Geraet, Konto};
use kern::{Anbieter, Fehler, SUITE, anbieter::SUITE_ID};
use openmls::prelude::*;

#[test]
fn suite_und_version() {
    assert_eq!(u16::from(SUITE), SUITE_ID);
    assert_eq!(kern::VERSION, 1);
}

#[test]
fn zustand_export_import() {
    let anbieter = Anbieter::neu().unwrap();
    let geraet = Geraet::neu(&Konto::neu("alice").unwrap()).unwrap();
    let config = MlsGroupCreateConfig::builder().ciphersuite(SUITE).build();
    let gruppe = MlsGroup::new(
        &anbieter,
        &geraet,
        &config,
        geraet.credential_mit_schluessel().unwrap(),
    )
    .unwrap();
    let blob = anbieter.exportieren().unwrap();
    assert!(anbieter.eintraege() > 0);

    let zurueck = Anbieter::importieren(&blob).unwrap();
    assert_eq!(zurueck.eintraege(), anbieter.eintraege());
    assert_eq!(*zurueck.exportieren().unwrap(), *blob);
    let geladen = MlsGroup::load(zurueck.storage(), gruppe.group_id())
        .unwrap()
        .expect("group restored");
    assert_eq!(geladen.epoch(), gruppe.epoch());

    let mut falsch = blob.to_vec();
    falsch[0] = 9;
    assert_eq!(
        Anbieter::importieren(&falsch).err(),
        Some(Fehler::Version(9))
    );
    assert!(Anbieter::importieren(&blob[..blob.len() - 1]).is_err());
}
