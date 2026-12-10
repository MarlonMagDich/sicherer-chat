import Foundation
import XCTest
@testable import ChatLogik

@MainActor
final class GeraeteeinstellungenTests: XCTestCase {
    private func leer() -> UserDefaults {
        let name = "test.\(UUID().uuidString)"
        return UserDefaults(suiteName: name)!
    }

    func testBildschutzKeineEinstellungMehr() async {
        let s = leer()
        s.set(false, forKey: "geraet.bildschutz")
        _ = Geraeteeinstellungen(speicher: s)
        XCTAssertNil(s.object(forKey: "geraet.bildschutz"))
        XCTAssertNotEqual(Bildschutz.bildschirmfotoText(geschuetzt: true), Bildschutz.bildschirmfotoText(geschuetzt: false))
    }

    func testBildschutzZustand() async {
        XCTAssertEqual(Bildschutz.zustand(an: true, aktiv: true, aufnahme: false), .frei)
        XCTAssertEqual(Bildschutz.zustand(an: true, aktiv: false, aufnahme: false), .abgedeckt)
        XCTAssertEqual(Bildschutz.zustand(an: true, aktiv: true, aufnahme: true), .aufnahme)
        XCTAssertEqual(Bildschutz.zustand(an: false, aktiv: false, aufnahme: true), .frei)
        // FE-02: the lock screen has no content – no black cover during the Face ID prompt;
        // screen recording is still covered.
        XCTAssertEqual(Bildschutz.zustand(an: true, aktiv: false, aufnahme: false, ohneInhalt: true), .frei)
        XCTAssertEqual(Bildschutz.zustand(an: true, aktiv: false, aufnahme: true, ohneInhalt: true), .aufnahme)
    }
}

final class SpeicherortTests: XCTestCase {
    func testVerzeichnisWirdAngelegt() throws {
        let d = FileManager.default.temporaryDirectory.appendingPathComponent("speicherort-\(UUID().uuidString)/chat")
        try Speicherort.vorbereiten(d)
        var istOrdner: ObjCBool = false
        XCTAssertTrue(FileManager.default.fileExists(atPath: d.path, isDirectory: &istOrdner))
        XCTAssertTrue(istOrdner.boolValue)
        try Speicherort.vorbereiten(d) // idempotent
        #if canImport(Darwin)
        // The flag itself (review BA-23): read back from a fresh URL, no cached resource values.
        let werte = try URL(fileURLWithPath: d.path).resourceValues(forKeys: [.isExcludedFromBackupKey])
        XCTAssertEqual(werte.isExcludedFromBackup, true)
        #endif
        XCTAssertTrue(Speicherort.backupText.contains("koppelst"))
        try? FileManager.default.removeItem(at: d.deletingLastPathComponent())
    }
}

@MainActor
final class GeraetewarnungTests: XCTestCase {
    func testRegelStandardWarnen() async {
        let s = UserDefaults(suiteName: "test.\(UUID().uuidString)")!
        let sauber = Geraeteeinstellungen(speicher: s)
        XCTAssertEqual(sauber.unsicher, .warnen)
        XCTAssertFalse(sauber.warnungZeigen)
        XCTAssertFalse(sauber.entsperrenGesperrt)

        let e = Geraeteeinstellungen(speicher: s, verdacht: true)
        XCTAssertTrue(e.warnungZeigen)
        XCTAssertFalse(e.entsperrenGesperrt)
        e.warnungBestaetigt = true
        XCTAssertFalse(e.warnungZeigen)

        e.unsicher = .sperren
        let neu = Geraeteeinstellungen(speicher: s, verdacht: true)
        XCTAssertEqual(neu.unsicher, .sperren)
        XCTAssertTrue(neu.entsperrenGesperrt)
        XCTAssertFalse(neu.warnungZeigen)
    }

    func testEhrlicherText() async {
        XCTAssertEqual(Geraetewarnung.grundsatz,
                       "Auf gejailbreakten oder gerooteten Geräten kann die Verschlüsselung umgangen werden.")
    }
}

final class PushTests: XCTestCase {
    func testTokenAlsHex() {
        XCTAssertEqual(Push.hex(Data([0x00, 0xab, 0x10, 0xff])), "00ab10ff")
        XCTAssertEqual(Push.hex(Data(repeating: 0xcd, count: 32)).count, 64)
    }
}
