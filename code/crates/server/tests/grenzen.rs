//! Resource limits (BA-13 T08, findings PB-02 … PB-12 of the security review).

use std::net::IpAddr;

use server::Fehler;
use server::begrenzung::{Begrenzer, ClientIp};

fn ip(text: &str) -> ClientIp {
    ClientIp(Some(text.parse::<IpAddr>().unwrap()))
}

/// PB-03: IPv6 clients are limited per /64, the counter map is bounded.
#[test]
fn ipv6_pro_64_und_begrenzte_tabelle() {
    let b = Begrenzer::default();
    // 10 addresses from one /64 share the limit of 3.
    let mut ergebnisse = Vec::new();
    for i in 0..10 {
        let a = ip(&format!("2001:db8:1:2::{i:x}"));
        ergebnisse.push(b.zaehlen(a.schluessel("anmeldung"), (3, 3600), 1000));
    }
    assert_eq!(ergebnisse.iter().filter(|e| e.is_ok()).count(), 3);
    // Another /64 has its own budget; IPv4-mapped IPv6 counts as the IPv4 address.
    b.zaehlen(
        ip("2001:db8:1:3::1").schluessel("anmeldung"),
        (3, 3600),
        1000,
    )
    .unwrap();
    assert_eq!(
        ip("::ffff:203.0.113.9").schluessel("x"),
        ip("203.0.113.9").schluessel("x")
    );

    // Full table: ended windows are dropped, else new keys are refused, known keys still count.
    let b = Begrenzer::mit_kapazitaet(100);
    for i in 0..100 {
        b.zaehlen(format!("alt{i}"), (5, 60), 0).unwrap();
    }
    b.zaehlen("neu".into(), (5, 60), 120).unwrap();
    assert_eq!(b.anzahl(), 1, "ended windows dropped on overflow");
    for i in 0..99 {
        b.zaehlen(format!("voll{i}"), (5, 3600), 120).unwrap();
    }
    assert_eq!(
        b.zaehlen("noch".into(), (5, 3600), 120),
        Err(Fehler::ZuViele)
    );
    b.zaehlen("voll1".into(), (5, 3600), 120).unwrap();
    assert_eq!(b.anzahl(), 100);
}
