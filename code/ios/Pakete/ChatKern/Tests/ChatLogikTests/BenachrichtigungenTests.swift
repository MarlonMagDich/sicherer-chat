import Foundation
import XCTest
@testable import ChatLogik

@MainActor
final class BenachrichtigungenTests: XCTestCase {
    private func leer() -> UserDefaults {
        UserDefaults(suiteName: "test.\(UUID().uuidString)")!
    }

    func testStandardwerte() async {
        let b = Benachrichtigungen(speicher: leer())
        XCTAssertTrue(b.an)
        XCTAssertEqual(b.ton, .eigen)
    }

    func testWerteBleibenGespeichert() async {
        let s = leer()
        let b = Benachrichtigungen(speicher: s)
        b.an = false
        b.ton = .aus
        let neu = Benachrichtigungen(speicher: s)
        XCTAssertFalse(neu.an)
        XCTAssertEqual(neu.ton, .aus)
        neu.ton = .standard
        XCTAssertEqual(Benachrichtigungen(speicher: s).ton, .standard)
    }

    func testUnbekannterTonWirdEigen() async {
        let s = leer()
        s.set("laut", forKey: Benachrichtigungen.Schluessel.ton)
        XCTAssertEqual(Benachrichtigungen(speicher: s).ton, .eigen)
    }

    func testKernwerteUndBeschriftungen() async {
        XCTAssertEqual(Benachrichtigungston.allCases.map(\.rawValue), ["eigen", "standard", "aus"])
        XCTAssertEqual(Benachrichtigungston.eigen.titel, "Eigener Ton")
        XCTAssertEqual(Benachrichtigungston.standard.titel, "Standardton")
        XCTAssertEqual(Benachrichtigungston.aus.titel, "Kein Ton")
    }

    func testAppModellNutztUebergebeneEinstellungen() async {
        let b = Benachrichtigungen(speicher: leer())
        let ordner = FileManager.default.temporaryDirectory.appendingPathComponent("benachrichtigungen-\(UUID().uuidString)")
        let app = AppModell(konfiguration: .init(server: "http://127.0.0.1:9", onion: nil, verzeichnis: ordner),
                            benachrichtigungen: b)
        XCTAssertTrue(app.benachrichtigungen === b)
    }
}
