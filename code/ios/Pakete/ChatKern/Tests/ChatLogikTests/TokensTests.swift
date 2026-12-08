import Foundation
import XCTest
@testable import ChatLogik

final class TokensTests: XCTestCase {
    /// Every colour token of tokens.css (dark :root and light media block) matches Tokens.farben.
    func testFarbenWieImCss() throws {
        let css = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().appendingPathComponent("../../../../../web/src/stil/tokens.css")
        guard let text = try? String(contentsOf: css, encoding: .utf8) else {
            throw XCTSkip("web/src/stil/tokens.css nicht vorhanden")
        }
        let teile = text.components(separatedBy: "@media (prefers-color-scheme: light)")
        XCTAssertEqual(teile.count, 2)
        let dunkel = werte(teile[0])
        let hell = werte(teile[1])
        XCTAssertEqual(Set(dunkel.keys).intersection(Tokens.farben.keys), Set(Tokens.farben.keys))
        for (name, paar) in Tokens.farben {
            XCTAssertEqual(dunkel[name], paar.dunkel, "dunkel \(name)")
            XCTAssertEqual(hell[name], paar.hell, "hell \(name)")
        }
    }

    func testKomponenten() {
        let f = Farbwert(0xFF8A80)
        XCTAssertEqual(f.rot, 1)
        XCTAssertEqual(f.gruen, Double(0x8A) / 255)
        XCTAssertEqual(f.blau, Double(0x80) / 255)
    }

    /// `--name: #rrggbb;` and `--name: rgb(r g b / a);` lines of a CSS block.
    private func werte(_ block: String) -> [String: Farbwert] {
        var aus: [String: Farbwert] = [:]
        for zeile in block.split(separator: "\n") {
            let z = zeile.trimmingCharacters(in: .whitespaces)
            guard z.hasPrefix("--"), let doppel = z.firstIndex(of: ":") else { continue }
            let name = String(z[z.index(z.startIndex, offsetBy: 2)..<doppel])
            var wert = z[z.index(after: doppel)...].trimmingCharacters(in: .whitespaces)
            if wert.hasSuffix(";") { wert.removeLast() }
            if wert.hasPrefix("#"), wert.count == 7, let rgb = UInt32(wert.dropFirst(), radix: 16) {
                aus[name] = Farbwert(rgb)
            } else if wert.hasPrefix("rgb(") {
                let innen = wert.dropFirst(4).dropLast().replacingOccurrences(of: "/", with: " ")
                let zahlen = innen.split(separator: " ").compactMap { Double($0) }
                guard zahlen.count == 4 else { continue }
                let rgb = (UInt32(zahlen[0]) << 16) | (UInt32(zahlen[1]) << 8) | UInt32(zahlen[2])
                aus[name] = Farbwert(rgb, deckkraft: zahlen[3])
            }
        }
        return aus
    }
}
