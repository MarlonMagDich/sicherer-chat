//! Application messages with padding and version byte (BA-03 T05).

use kern::gruppe::Gruppe;
use kern::identitaet::{Geraet, Konto};
use kern::nachricht::{Empfangen, empfangen, senden, senden_mit_version};
use kern::{Anbieter, Fehler, schluesselpakete};

#[test]
fn senden_empfangen() {
    let (aa, ga) = (
        Anbieter::neu().unwrap(),
        Geraet::neu(&Konto::neu("a").unwrap()).unwrap(),
    );
    let (ab, gb) = (
        Anbieter::neu().unwrap(),
        Geraet::neu(&Konto::neu("b").unwrap()).unwrap(),
    );
    let mut xa = Gruppe::erstellen(&aa, &ga).unwrap();
    let p = schluesselpakete::erzeugen(&ab, &gb, 1).unwrap().remove(0);
    let aus = xa.hinzufuegen(&aa, &ga, &[&p]).unwrap();
    xa.bestaetigt(&aa).unwrap();
    let mut xb = Gruppe::beitreten(&ab, &aus.welcome.unwrap()).unwrap();

    let kurz = senden(&mut xa, &aa, &ga, b"Hallo").unwrap();
    let lang = senden(&mut xa, &aa, &ga, &[1u8; 900]).unwrap();
    assert_eq!(kurz.len(), lang.len(), "same bucket, same size");
    let groesser = senden(&mut xa, &aa, &ga, &[1u8; 2000]).unwrap();
    assert!(groesser.len() > kurz.len() + 3000);

    for (m, erwartet) in [(&lang, vec![1u8; 900]), (&kurz, b"Hallo".to_vec())] {
        assert_eq!(
            empfangen(&mut xb, &ab, m, false).unwrap(),
            Empfangen::Nachricht {
                daten: erwartet,
                absender: xa.eigener_index()
            }
        );
    }
    empfangen(&mut xb, &ab, &groesser, false).unwrap();

    let v2 = senden_mit_version(&mut xa, &aa, &ga, 2, b"zukunft").unwrap();
    assert_eq!(empfangen(&mut xb, &ab, &v2, false), Err(Fehler::Version(2)));
    // Normal sending still works afterwards.
    let ok = senden(&mut xa, &aa, &ga, b"weiter").unwrap();
    assert!(matches!(
        empfangen(&mut xb, &ab, &ok, false),
        Ok(Empfangen::Nachricht { .. })
    ));
}
