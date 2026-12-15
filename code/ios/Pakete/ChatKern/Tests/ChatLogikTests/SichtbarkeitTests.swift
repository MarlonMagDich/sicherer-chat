import XCTest
@testable import ChatLogik

/// AE-20: who a screenshot concerns.
final class SichtbarkeitTests: XCTestCase {
    @MainActor
    func testOffenerChatGewinnt() async {
        let s = Sichtbarkeit()
        XCTAssertNil(s.ziel)
        s.zeileSichtbar(gruppe: "b", liste: "Chatliste")
        s.zeileSichtbar(gruppe: "a", liste: "Chatliste")
        XCTAssertEqual(s.ziel, .init(gruppen: ["a", "b"], beschreibung: "Chatliste"))
        s.chatOffen(gruppe: "a", titel: "anna", istGruppe: false)
        XCTAssertEqual(s.ziel, .init(gruppen: ["a"], beschreibung: "Chat mit anna"))
        s.chatZu(gruppe: "x")
        XCTAssertEqual(s.ziel?.gruppen, ["a"])
        s.chatZu(gruppe: "a")
        s.zeileWeg(gruppe: "b")
        XCTAssertEqual(s.ziel, .init(gruppen: ["a"], beschreibung: "Chatliste"))
    }

    @MainActor
    func testListeWechselt() async {
        let s = Sichtbarkeit()
        s.zeileSichtbar(gruppe: "a", liste: "Chatliste")
        s.zeileSichtbar(gruppe: "k", liste: "Kontaktliste")
        XCTAssertEqual(s.ziel, .init(gruppen: ["k"], beschreibung: "Kontaktliste"))
        s.chatOffen(gruppe: "g", titel: "Familie", istGruppe: true)
        XCTAssertEqual(s.ziel?.beschreibung, "Gruppe Familie")
    }
}
