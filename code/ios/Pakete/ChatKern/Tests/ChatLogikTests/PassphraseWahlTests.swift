import Foundation
import Klient
import XCTest
@testable import ChatLogik

/// AE-19: new passphrase / emergency passphrase only generated, regenerate unlimited, recall check.
final class PassphraseWahlTests: XCTestCase {
    func testNeuErzeugenUnbegrenzt() {
        var w = PassphraseWahl()
        var gesehen: Set<String> = [w.vorschlag.text]
        for _ in 0..<30 {
            w.neuErzeugen()
            XCTAssertTrue(passphraseGeneriert(passphrase: w.vorschlag.text))
            gesehen.insert(w.vorschlag.text)
        }
        XCTAssertEqual(gesehen.count, 31)
    }

    func testAbfrage() throws {
        var w = PassphraseWahl()
        XCTAssertNil(w.abfrage)
        XCTAssertFalse(w.abfrageVollstaendig)
        XCTAssertFalse(w.bestanden)
        w.zurAbfrage()
        let a = try XCTUnwrap(w.abfrage)
        XCTAssertEqual(a.fragen.count, 3)
        for f in a.fragen { w.antworten[f.id] = "falsch" }
        XCTAssertTrue(w.abfrageVollstaendig)
        XCTAssertFalse(w.bestanden)
        for f in a.fragen { w.antworten[f.id] = f.antwort }
        XCTAssertTrue(w.bestanden)
        // Regenerating drops the started check and its answers.
        let alt = w.vorschlag.text
        w.neuErzeugen()
        XCTAssertNotEqual(w.vorschlag.text, alt)
        XCTAssertNil(w.abfrage)
        XCTAssertTrue(w.antworten.isEmpty)
        // „Wörter noch einmal zeigen“ keeps the words.
        w.zurAbfrage()
        let text = w.vorschlag.text
        w.zurueck()
        XCTAssertNil(w.abfrage)
        XCTAssertEqual(w.vorschlag.text, text)
    }
}
