//! BA-02 T06 gate, native: OpenMLS 0x004E with 2 and 3 members, Update commit, ML-DSA-65.

#[test]
fn openmls_xwing_gate() {
    let b = kern::gate::rundlauf().expect("gate");
    assert_eq!(b.suite, 0x004E);
    assert_eq!(b.mitglieder, 3);
    assert_eq!(b.epoche, 3);
    assert_eq!(b.nachrichten, 6);
    assert_eq!(b.mldsa_signatur, 3309);
    println!("native {}", b.zusammenfassung());
}
