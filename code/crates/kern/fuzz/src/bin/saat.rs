//! Writes valid seed inputs for every fuzz target to `corpus/<target>/` (run from
//! crates/kern/fuzz: `cargo run --release --bin saat`).

use std::fs;

use kern::gruppeninfo::Gruppeninfo;
use kern::polster;
use kern::sitzung::Sitzung;
use kern::umschlag::Art;
use kern_fuzz::Umgebung;

fn schreiben(ziel: &str, name: &str, daten: &[u8]) {
    let pfad = format!("corpus/{ziel}");
    fs::create_dir_all(&pfad).unwrap();
    fs::write(format!("{pfad}/{name}"), daten).unwrap();
}

fn mit(wahl: u8, daten: &[u8]) -> Vec<u8> {
    let mut v = vec![wahl];
    v.extend_from_slice(daten);
    v
}

fn main() {
    let mut u = Umgebung::neu();
    let g = u.gruppe.clone();

    schreiben("rahmen", "kurz", &polster::polstern(b"hallo").unwrap());
    schreiben("rahmen", "4k", &polster::polstern(&[7; 2000]).unwrap());
    let info = Gruppeninfo {
        name: "Familie".into(),
        admins: vec![[1; 32], [2; 32]],
    };
    schreiben("rahmen", "gruppeninfo", &info.kodieren().unwrap());

    let ausweis = u.alice.postfachausweis().unwrap();
    let id_alice = u.alice.identitaet().unwrap();
    let umschlag = u
        .bob
        .verschliessen(&ausweis, &id_alice, Art::Kontaktanfrage, b"anfrage")
        .unwrap();
    schreiben("umschlag", "anfrage", &umschlag);

    let paket = u.bob.schluesselpakete(1).unwrap().remove(0);
    let id_bob = u.bob.identitaet().unwrap();
    let code = kern::kopplung::Kopplung::neu().unwrap().code().unwrap();
    schreiben("nachweise", "paket", &mit(0, &paket));
    schreiben(
        "nachweise",
        "ausweis",
        &mit(1, &u.alice.postfachausweis().unwrap()),
    );
    schreiben("nachweise", "identitaet", &mit(2, &id_bob));
    schreiben("nachweise", "kopplungscode", &mit(3, &code));
    schreiben(
        "nachweise",
        "fremdausweis",
        &mit(4, &u.bob.postfachausweis().unwrap()),
    );

    let nachricht = u.bob.senden(&g, b"hallo").unwrap();
    schreiben("mls", "anwendung", &mit(0, &nachricht));
    let update = u.bob.aktualisieren(&g).unwrap();
    schreiben("mls", "commit", &mit(0, &update.commit));
    let mut carol = Sitzung::neu("carol").unwrap();
    let neu = carol.gruppe_erstellen().unwrap();
    let p = u.alice.schluesselpakete(1).unwrap().remove(0);
    let aus = carol.hinzufuegen(&neu, &[&p]).unwrap();
    schreiben("mls", "welcome", &mit(1, &aus.welcome.unwrap()));
    println!("seeds written to corpus/");
}
