//! BA-02 gate: PQXDH session + SPQR round trip (native).

#[test]
fn pqxdh_und_spqr_rundlauf() {
    let beleg = kern::spike::rundlauf(1_764_806_400_000).expect("round trip");
    println!("{}", beleg.zusammenfassung());
    assert_eq!(beleg.nachrichten, 4);
    assert!(beleg.pq_ratchet_bytes.iter().all(|&b| b > 0));
}
