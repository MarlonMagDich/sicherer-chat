import Foundation
import XCTest
@testable import ChatLogik

@MainActor
final class GeraeteeinstellungenTests: XCTestCase {
    private func leer() -> UserDefaults {
        let name = "test.\(UUID().uuidString)"
        return UserDefaults(suiteName: name)!
    }

    func testBildschutzStandardAnUndGespeichert() async {
        let s = leer()
        let e = Geraeteeinstellungen(speicher: s)
        XCTAssertTrue(e.bildschutz)
        e.bildschutz = false
        XCTAssertFalse(Geraeteeinstellungen(speicher: s).bildschutz)
    }

    func testBildschutzZustand() async {
        XCTAssertEqual(Bildschutz.zustand(an: true, aktiv: true, aufnahme: false), .frei)
        XCTAssertEqual(Bildschutz.zustand(an: true, aktiv: false, aufnahme: false), .abgedeckt)
        XCTAssertEqual(Bildschutz.zustand(an: true, aktiv: true, aufnahme: true), .aufnahme)
        XCTAssertEqual(Bildschutz.zustand(an: false, aktiv: false, aufnahme: true), .frei)
    }
}
