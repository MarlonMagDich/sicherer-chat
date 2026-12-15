import Foundation

/// Typed or pasted contact/invite codes (R-34, AE-21): NFKC (fullwidth characters), every dash
/// variant becomes „-“, whitespace and invisible characters go. Core and server forgive the
/// same, this only keeps what is sent clean.
public enum Codes {
    private static let unsichtbar: Set<UInt32> = [0x00AD, 0x200B, 0x200C, 0x200D, 0x2060, 0xFEFF]

    static func istStrich(_ s: Unicode.Scalar) -> Bool {
        (0x2010...0x2015).contains(s.value) || [0x2212, 0xFE63, 0xFF0D].contains(s.value)
    }

    public static func bereinigen(_ text: String) -> String {
        var aus = String.UnicodeScalarView()
        for s in text.precomposedStringWithCompatibilityMapping.unicodeScalars {
            if s.properties.isWhitespace || unsichtbar.contains(s.value) { continue }
            aus.append(istStrich(s) ? "-" : s)
        }
        return String(aus)
    }
}
