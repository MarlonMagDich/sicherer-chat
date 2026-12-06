//! Device linking (BA-09 T01/T03): QR code, co-signed credential, shared account identity,
//! own devices as leaves in 1:1 and real groups, removal locks the device out.

use kern::kopplung::Kopplung;
use kern::nachricht::Empfangen;
use kern::sitzung::Sitzung;

fn koppeln(alt: &Sitzung, daten: &[u8]) -> (Sitzung, Vec<u8>) {
    let k = Kopplung::neu().unwrap();
    let code = k.code().unwrap();
    let u = alt.kopplung_verschliessen(&code, daten).unwrap();
    let (s, d) = k.abschliessen(&u).unwrap();
    (s, d.to_vec())
}

fn paket(s: &Sitzung) -> Vec<u8> {
    s.schluesselpakete(1).unwrap().remove(0)
}

fn nachricht(s: &mut Sitzung, id: &[u8], bytes: &[u8]) -> Vec<u8> {
    match s.empfangen(id, bytes, false).unwrap() {
        Empfangen::Nachricht { daten, .. } => daten,
        Empfangen::Gruppe(_) => panic!("expected application message"),
    }
}

fn commit(s: &mut Sitzung, id: &[u8], bytes: &[u8]) {
    match s.empfangen(id, bytes, true).unwrap() {
        Empfangen::Gruppe(_) => {}
        Empfangen::Nachricht { .. } => panic!("expected commit"),
    }
}

#[test]
fn neues_geraet_teilt_identitaet() {
    let a1 = Sitzung::neu("alice").unwrap();
    let k = Kopplung::neu().unwrap();
    let code = k.code().unwrap();
    assert!(code.len() < 1300, "QR payload {} B", code.len());
    let (a2, d) = koppeln(&a1, b"schnappschuss");
    assert_eq!(d, b"schnappschuss");
    assert_eq!(a2.benutzername(), "alice");
    assert_eq!(a2.identitaet().unwrap(), a1.identitaet().unwrap());
    assert_ne!(a2.geraet_id(), a1.geraet_id());
    assert_ne!(a2.serverschluessel().0, a1.serverschluessel().0);
    assert_eq!(a2.serverschluessel().1, a1.serverschluessel().1);
    assert_ne!(a2.postfachausweis().unwrap(), a1.postfachausweis().unwrap());
    // Key packages of the new device carry a valid co-signed credential of the account.
    let info = a1.paket_info(&paket(&a2)).unwrap();
    assert_eq!(info.identitaet, a1.identitaet().unwrap());
    assert_eq!(info.geraet_id, a2.geraet_id());
    // Survives export/import like any session.
    let a2b = Sitzung::importieren(&a2.exportieren().unwrap()).unwrap();
    assert_eq!(a2b.geraet_id(), a2.geraet_id());
    // An envelope for another QR code does not open; a used code cannot be answered twice.
    let u = a1.kopplung_verschliessen(&code, b"x").unwrap();
    assert!(Kopplung::neu().unwrap().abschliessen(&u).is_err());
    assert!(k.abschliessen(&u).is_ok());
    let mut kaputt = Kopplung::neu().unwrap().code().unwrap();
    kaputt[0] = 9;
    assert!(a1.kopplung_verschliessen(&kaputt, b"x").is_err());
}

#[test]
fn eigenes_geraet_im_chat_und_entfernen() {
    let mut a1 = Sitzung::neu("alice").unwrap();
    let mut b = Sitzung::neu("bert").unwrap();
    let id = a1.gruppe_erstellen().unwrap();
    let w = a1.hinzufuegen(&id, &[&paket(&b)]).unwrap();
    a1.bestaetigt(&id).unwrap();
    b.beitreten(&w.welcome.unwrap()).unwrap();

    let (mut a2, _) = koppeln(&a1, b"");
    let add = a1.hinzufuegen(&id, &[&paket(&a2)]).unwrap();
    a1.bestaetigt(&id).unwrap();
    commit(&mut b, &id, &add.commit);
    a2.beitreten(&add.welcome.unwrap()).unwrap();
    assert_eq!(b.mitglieder(&id).unwrap().len(), 3);

    // Own sent messages reach the other own device; contact messages reach both.
    let m = a2.senden(&id, b"von a2").unwrap();
    assert_eq!(nachricht(&mut b, &id, &m), b"von a2");
    assert_eq!(nachricht(&mut a1, &id, &m), b"von a2");
    let m = b.senden(&id, b"von b").unwrap();
    assert_eq!(nachricht(&mut a1, &id, &m), b"von b");
    assert_eq!(nachricht(&mut a2, &id, &m), b"von b");

    // Removing the device: the next epoch is closed to it.
    let blatt = a1
        .mitglieder(&id)
        .unwrap()
        .into_iter()
        .find(|x| x.geraet_id == a2.geraet_id())
        .unwrap()
        .index;
    let rm = a1.entfernen(&id, &[blatt]).unwrap();
    a1.bestaetigt(&id).unwrap();
    commit(&mut b, &id, &rm.commit);
    let _ = a2.empfangen(&id, &rm.commit, true);
    let m = b.senden(&id, b"geheim").unwrap();
    assert_eq!(nachricht(&mut a1, &id, &m), b"geheim");
    assert!(!matches!(
        a2.empfangen(&id, &m, false),
        Ok(Empfangen::Nachricht { .. })
    ));
}

#[test]
fn eigenes_geraet_in_gruppe_ohne_adminrecht() {
    let mut a1 = Sitzung::neu("alice").unwrap();
    let mut b = Sitzung::neu("bert").unwrap();
    let id = b.gruppe_erstellen_mit_name("Team").unwrap();
    let w = b.hinzufuegen(&id, &[&paket(&a1)]).unwrap();
    b.bestaetigt(&id).unwrap();
    a1.beitreten(&w.welcome.unwrap()).unwrap();
    assert!(
        !a1.mitglieder(&id)
            .unwrap()
            .iter()
            .any(|m| m.admin && m.benutzername == "alice")
    );

    // A non-admin may add its own new device and remove it again (gruppeninfo policy).
    let (mut a2, _) = koppeln(&a1, b"");
    let add = a1.hinzufuegen(&id, &[&paket(&a2)]).unwrap();
    a1.bestaetigt(&id).unwrap();
    commit(&mut b, &id, &add.commit);
    a2.beitreten(&add.welcome.unwrap()).unwrap();
    let blatt = b
        .mitglieder(&id)
        .unwrap()
        .into_iter()
        .find(|x| x.geraet_id == a2.geraet_id())
        .unwrap()
        .index;
    let rm = a1.entfernen(&id, &[blatt]).unwrap();
    a1.bestaetigt(&id).unwrap();
    commit(&mut b, &id, &rm.commit);
    assert_eq!(b.mitglieder(&id).unwrap().len(), 2);

    // A foreign device (another account) may not be added by a non-admin.
    let c = Sitzung::neu("carl").unwrap();
    assert!(a1.hinzufuegen(&id, &[&paket(&c)]).is_err());
}
