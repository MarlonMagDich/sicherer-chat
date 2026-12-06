//! Shared fuzz state: one session with a two-member group, created once per process.

use std::sync::{Mutex, OnceLock};

use kern::sitzung::Sitzung;

pub struct Umgebung {
    /// Receiver: member of `gruppe`, owner of the inbox key envelopes are sealed to.
    pub alice: Sitzung,
    /// Second member (sender of the seed messages).
    pub bob: Sitzung,
    pub gruppe: Vec<u8>,
}

impl Umgebung {
    pub fn neu() -> Self {
        let mut alice = Sitzung::neu("alice").expect("alice");
        let mut bob = Sitzung::neu("bob").expect("bob");
        let gruppe = alice.gruppe_erstellen().expect("group");
        let paket = bob.schluesselpakete(1).expect("key package").remove(0);
        let aus = alice.hinzufuegen(&gruppe, &[&paket]).expect("add");
        alice.bestaetigt(&gruppe).expect("ack");
        bob.beitreten(&aus.welcome.expect("welcome")).expect("join");
        Self { alice, bob, gruppe }
    }
}

pub fn umgebung() -> &'static Mutex<Umgebung> {
    static U: OnceLock<Mutex<Umgebung>> = OnceLock::new();
    U.get_or_init(|| Mutex::new(Umgebung::neu()))
}
