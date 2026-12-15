import XCTest
@testable import ChatLogik

/// R-34: pasted „−“/„–“, odd spaces and fullwidth characters become a plain code.
final class CodesTests: XCTestCase {
    func testStricheUndLeerzeichen() {
        for text in [
            "ab12\u{2212}cd34\u{2212}ef56",
            "ab12\u{2013}cd34\u{2014}ef56",
            "ab12\u{2010}cd34\u{2011}ef56",
            "ab12\u{2012}cd34\u{2015}ef56",
            "ab12\u{FE63}cd34\u{FF0D}ef56",
            " ab12-cd34-\u{00A0}\u{2009}ef56\n",
            "\u{FEFF}ab12-\u{200B}cd34-\u{00AD}ef56",
        ] {
            XCTAssertEqual(Codes.bereinigen(text), "ab12-cd34-ef56", text)
        }
        XCTAssertEqual(Codes.bereinigen("\u{FF21}\u{FF22}\u{FF11}\u{FF12}\u{2013}cd34"), "AB12-cd34")
    }
}
