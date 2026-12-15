import Foundation
import Klient
import XCTest
@testable import ChatLogik

final class AnhaengeTests: XCTestCase {
    private let mb = 1024 * 1024

    private func bild(_ groesse: Int) -> Auswahlanhang {
        Auswahlanhang(name: "bild.jpg", typ: "image/jpeg", inhalt: Data(count: groesse), vorschau: nil)
    }

    func testGesamtgroesseUndEntfernen() {
        var a = Anhangauswahl(anhaenge: [bild(10 * mb), bild(10 * mb), bild(6 * mb)], einmal: false)
        XCTAssertEqual(a.zusammenfassung, "3 Bilder · 26,0 MB")
        XCTAssertEqual(a.problem, "Die Auswahl ist zusammen zu groß (26,0 MB). Erlaubt sind höchstens 25 MB pro Sendung.")
        XCTAssertFalse(a.sendbar)
        // Removing one image in the preview makes the batch sendable.
        a.entfernen(a.anhaenge[2].id)
        XCTAssertNil(a.problem)
        XCTAssertTrue(a.sendbar)
        XCTAssertEqual(a.zusammenfassung, "2 Bilder · 20,0 MB")
        a.entfernen(a.anhaenge[0].id)
        a.entfernen(a.anhaenge[0].id)
        XCTAssertFalse(a.sendbar)
        XCTAssertEqual(a.problem, "Es ist nichts ausgewählt.")
    }

    func testGemischteAnhaenge() {
        let a = Anhangauswahl(anhaenge: [bild(1000), Auswahlanhang(name: "a.pdf", typ: "application/pdf", inhalt: Data(count: 2048), vorschau: nil)], einmal: true)
        XCTAssertEqual(a.zusammenfassung, "2 Anhänge · 2 KB")
        XCTAssertTrue(a.einmal)
    }
}
