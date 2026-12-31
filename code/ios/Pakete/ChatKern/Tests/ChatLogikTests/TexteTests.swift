import Foundation
import Klient
import XCTest
@testable import ChatLogik

final class TexteTests: XCTestCase {
    private func nachricht(eigen: Bool, einmal: Bool = true, geoeffnet: Bool = false, von: [String] = [],
                           text: String = "geheim", datei: DateiAnsicht? = nil) -> NachrichtAnsicht {
        NachrichtAnsicht(id: "n1", eigen: eigen, text: text, zeitMs: 0, zustand: eigen ? .gesendet : nil,
                         sendestatus: eigen ? .gesendet : nil, absender: eigen ? nil : "anna", absenderIdentitaet: nil, absenderMarke: "", absenderWarnung: nil, datei: datei,
                         einmal: einmal, geoeffnet: geoeffnet, geoeffnetVon: von, unbekannt: false, loeschtInMs: 0, system: false, systemart: nil)
    }

    func testEinmalPlatzhalter() {
        XCTAssertEqual(ChatModell.einmalText(nachricht(eigen: false)), "Einmal-Nachricht – antippen zum Öffnen")
        XCTAssertTrue(ChatModell.einmalOeffenbar(nachricht(eigen: false)))
        XCTAssertFalse(ChatModell.einmalOeffenbar(nachricht(eigen: false, geoeffnet: true)))
        XCTAssertFalse(ChatModell.einmalOeffenbar(nachricht(eigen: true)))
        XCTAssertFalse(ChatModell.einmalOeffenbar(nachricht(eigen: false, einmal: false)))
        XCTAssertEqual(ChatModell.einmalText(nachricht(eigen: true)), "Einmal-Nachricht – noch nicht geöffnet")
        XCTAssertEqual(ChatModell.einmalText(nachricht(eigen: true, geoeffnet: true, von: ["bert", "carla"])),
                       "Einmal-Nachricht – geöffnet von bert, carla")
    }

    func testVorschauVerraetEinmalInhaltNicht() {
        let zeile = Chatzeile(gruppe: "g", titel: "anna", art: .kontakt, letzte: nachricht(eigen: false),
                              ungelesen: 1, aktivitaetMs: 0, pausiert: false, beendet: false, gestoert: false,
                              ohneBildschirmschutz: [])
        XCTAssertEqual(Texte.vorschau(zeile), "Einmal-Nachricht")
        let bild = DateiAnsicht(name: "a.jpg", typ: "image/jpeg", groesse: 10, vorschau: nil, lokal: true, dauer: nil)
        var z2 = zeile
        z2.letzte = nachricht(eigen: true, einmal: false, text: "", datei: bild)
        XCTAssertEqual(Texte.vorschau(z2), "Du: Bild")
        z2.letzte = nachricht(eigen: false, einmal: false, text: "hallo\n  du")
        z2.art = .gruppe
        XCTAssertEqual(Texte.vorschau(z2), "anna: hallo du")
        z2.beendet = true
        XCTAssertEqual(Texte.vorschau(z2), "Nicht mehr Mitglied")
    }

    func testGroesseUndPruefung() {
        XCTAssertEqual(Texte.groesse(500), "500 B")
        XCTAssertEqual(Texte.groesse(2048), "2 KB")
        XCTAssertEqual(Texte.groesse(5 * 1024 * 1024 + 512 * 1024), "5,5 MB")
        XCTAssertEqual(Texte.dateiPruefen(0), "Die Datei ist leer.")
        XCTAssertEqual(Texte.dateiPruefen(26 * 1024 * 1024), "Die Datei ist zu groß (26,0 MB). Erlaubt sind höchstens 25 MB.")
        XCTAssertNil(Texte.dateiPruefen(1000))
    }

    func testGeraetestufe() {
        XCTAssertEqual(Texte.geraetestufe(.app), "App (geprüft)")
        XCTAssertEqual(Texte.geraetestufe(.warnung), "Gerät mit Warnung")
    }
}
