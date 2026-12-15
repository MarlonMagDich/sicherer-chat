import Klient
import XCTest
@testable import ChatLogik

/// AE-20: banner at the chat top.
final class ChatwarnungenTests: XCTestCase {
    func testKeineWarnung() {
        XCTAssertTrue(Chatwarnungen.liste(istGruppe: false, titel: "anna", stufe: .app, ohneSchutz: []).isEmpty)
        XCTAssertTrue(Chatwarnungen.liste(istGruppe: false, titel: "anna", stufe: nil, ohneSchutz: []).isEmpty)
    }

    func testEinzelchat() {
        let w = Chatwarnungen.liste(istGruppe: false, titel: "anna", stufe: .warnung, ohneSchutz: ["anna"])
        XCTAssertEqual(w.map(\.id), ["geraet", "bildschirmschutz"])
        XCTAssertEqual(w[1].titel, "Dein Kontakt hat keinen Screenshot-Schutz")
        XCTAssertTrue(w[1].text.contains("anna"))
    }

    func testGruppe() {
        let w = Chatwarnungen.liste(istGruppe: true, titel: "Familie", stufe: .warnung, ohneSchutz: ["anna", "bert"])
        XCTAssertEqual(w.map(\.id), ["bildschirmschutz"])
        XCTAssertEqual(w[0].titel, "Ohne Screenshot-Schutz: anna, bert")
    }
}
