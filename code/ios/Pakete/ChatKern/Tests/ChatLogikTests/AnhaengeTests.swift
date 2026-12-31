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

    func testSprachTexte() {
        XCTAssertEqual(Texte.dauer(0), "0:00")
        XCTAssertEqual(Texte.dauer(42), "0:42")
        XCTAssertEqual(Texte.dauer(245), "4:05")
        XCTAssertEqual(Texte.aufnahme(42), "0:42 · noch 4:18")
        XCTAssertEqual(Texte.aufnahme(300), "5:00 · noch 0:00")
        let d = DateiAnsicht(name: "sprachnachricht.m4a", typ: "audio/mp4", groesse: 900, vorschau: nil, lokal: true, dauer: 42)
        let n = NachrichtAnsicht(id: "n1", eigen: true, text: "", zeitMs: 0, zustand: .gesendet, sendestatus: .gesendet, absender: nil, absenderIdentitaet: nil, absenderMarke: "",
                                 absenderWarnung: nil, datei: d, einmal: false, geoeffnet: false, geoeffnetVon: [],
                                 unbekannt: false, loeschtInMs: 0, system: false, systemart: nil)
        let zeile = Chatzeile(gruppe: "g", titel: "anna", art: .kontakt, letzte: n, ungelesen: 0, aktivitaetMs: 0,
                              pausiert: false, beendet: false, gestoert: false, ohneBildschirmschutz: [])
        XCTAssertEqual(Texte.vorschau(zeile), "Du: Sprachnachricht (0:42)")
    }

    func testGemischteAnhaenge() {
        let a = Anhangauswahl(anhaenge: [bild(1000), Auswahlanhang(name: "a.pdf", typ: "application/pdf", inhalt: Data(count: 2048), vorschau: nil)], einmal: true)
        XCTAssertEqual(a.zusammenfassung, "2 Anhänge · 2 KB")
        XCTAssertTrue(a.einmal)
    }
}
