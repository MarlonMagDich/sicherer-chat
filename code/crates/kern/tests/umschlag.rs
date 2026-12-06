//! Envelope and mailbox (BA-03 T06).

use kern::gruppe::Gruppe;
use kern::identitaet::{Geraet, Konto};
use kern::umschlag::{Art, Postfachschluessel, oeffnen, verschliessen};
use kern::{Anbieter, Fehler, postfach, schluesselpakete};

#[test]
fn umschlag_rundlauf_und_manipulation() {
    let a = Anbieter::neu().unwrap();
    let konto = Konto::neu("bob").unwrap();
    let k = Postfachschluessel::neu(&a).unwrap();
    let ausweis = k.ausweis(&konto, [1; 16]).unwrap();
    let pk = ausweis.pruefen(&konto.identitaet()).unwrap().to_vec();
    assert_eq!(pk, k.oeffentlich());
    assert!(
        ausweis
            .pruefen(&Konto::neu("eve").unwrap().identitaet())
            .is_err()
    );
    let mut falsch = ausweis.clone();
    falsch.inhalt.geraet_id = [2; 16];
    assert!(falsch.pruefen(&konto.identitaet()).is_err());

    let u = verschliessen(&a, &pk, Art::Welcome, b"welcome-bytes").unwrap();
    assert!(!u.windows(3).any(|w| w == b"bob"), "no identity outside");
    let k2 = Postfachschluessel::importieren(&k.exportieren().unwrap()).unwrap();
    assert_eq!(
        oeffnen(&a, &k2, &u).unwrap(),
        (Art::Welcome, b"welcome-bytes".to_vec())
    );
    let kurz = verschliessen(&a, &pk, Art::Kontaktanfrage, b"x").unwrap();
    assert_eq!(kurz.len(), u.len(), "padded");

    let fremd = Postfachschluessel::neu(&a).unwrap();
    assert_eq!(oeffnen(&a, &fremd, &u), Err(Fehler::Signatur("envelope")));
    let mut m = u.clone();
    let i = m.len() - 5;
    m[i] ^= 1;
    assert_eq!(oeffnen(&a, &k, &m), Err(Fehler::Signatur("envelope")));
    let mut v = u.clone();
    v[0] = 2;
    assert_eq!(oeffnen(&a, &k, &v), Err(Fehler::Version(2)));
}

#[test]
fn postfach_pro_epoche() {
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

    let (pa, pb) = (
        postfach::ableiten(&xa, &aa).unwrap(),
        postfach::ableiten(&xb, &ab).unwrap(),
    );
    assert_eq!((pa.id, *pa.token), (pb.id, *pb.token));
    assert_ne!(pa.id, *pa.token);
    let h = postfach::token_hash(&aa, &pa.token).unwrap();
    assert_ne!(h, *pa.token);
    assert_eq!(h, postfach::token_hash(&ab, &pb.token).unwrap());

    let u = xb.aktualisieren(&ab, &gb).unwrap();
    xb.bestaetigt(&ab).unwrap();
    xa.verarbeiten(&aa, &u.commit, true).unwrap();
    let neu = postfach::ableiten(&xa, &aa).unwrap();
    assert_eq!(neu.epoche, 2);
    assert_ne!(neu.id, pa.id);
    assert_eq!(neu.id, postfach::ableiten(&xb, &ab).unwrap().id);
}
