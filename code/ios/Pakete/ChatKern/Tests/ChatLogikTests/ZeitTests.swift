import Foundation
import XCTest
@testable import ChatLogik

final class ZeitTests: XCTestCase {
    func testDeutscheTexte() {
        var k = Calendar(identifier: .gregorian)
        k.timeZone = TimeZone.current
        let jetzt = k.date(from: DateComponents(year: 2026, month: 12, day: 8, hour: 15))!
        let ms = { (d: Date) in UInt64(d.timeIntervalSince1970 * 1000) }
        let heute = k.date(from: DateComponents(year: 2026, month: 12, day: 8, hour: 9, minute: 5))!
        let gestern = k.date(from: DateComponents(year: 2026, month: 12, day: 7, hour: 23))!
        let frueher = k.date(from: DateComponents(year: 2026, month: 12, day: 3, hour: 12))!
        XCTAssertEqual(Zeit.trenner(ms: ms(heute), jetzt: jetzt, kalender: k), "Heute")
        XCTAssertEqual(Zeit.trenner(ms: ms(gestern), jetzt: jetzt, kalender: k), "Gestern")
        XCTAssertEqual(Zeit.trenner(ms: ms(frueher), jetzt: jetzt, kalender: k), "Donnerstag, 3. Dezember 2026")
        XCTAssertEqual(Zeit.liste(ms: ms(heute), jetzt: jetzt, kalender: k), "09:05")
        XCTAssertEqual(Zeit.liste(ms: ms(frueher), jetzt: jetzt, kalender: k), "03.12.26")
        XCTAssertEqual(Zeit.tagMonat(ms: ms(frueher)), "3. Dezember")
        XCTAssertEqual(Zeit.tag(frueher), "03.12.2026")
    }
}
