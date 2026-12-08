// Design tokens of web/src/stil/tokens.css (mmd.studio look), platform-neutral values. The
// SwiftUI side (App/Gestaltung) turns them into colours, fonts and styles; TokensTests keeps
// the colours in sync with the CSS file while it exists.

/// sRGB colour as 0xRRGGBB plus opacity.
public struct Farbwert: Equatable, Sendable {
    public let rgb: UInt32
    public let deckkraft: Double

    public init(_ rgb: UInt32, deckkraft: Double = 1) {
        self.rgb = rgb
        self.deckkraft = deckkraft
    }

    public var rot: Double { Double((rgb >> 16) & 0xFF) / 255 }
    public var gruen: Double { Double((rgb >> 8) & 0xFF) / 255 }
    public var blau: Double { Double(rgb & 0xFF) / 255 }
}

/// A token with its dark (default) and light value.
public struct Farbpaar: Equatable, Sendable {
    public let dunkel: Farbwert
    public let hell: Farbwert
}

public enum Tokens {
    /// CSS custom property name → colour pair, as in tokens.css.
    public static let farben: [String: Farbpaar] = [
        "bg": .init(dunkel: .init(0x0C0C0E), hell: .init(0xF6F6F7)),
        "fl": .init(dunkel: .init(0x161619), hell: .init(0xFFFFFF)),
        "text": .init(dunkel: .init(0xF5F5F6), hell: .init(0x0C0C0E)),
        "leise": .init(dunkel: .init(0x9A9AA3), hell: .init(0x5C5C66)),
        "grau": .init(dunkel: .init(0x777780), hell: .init(0x8A8A93)),
        "rand": .init(dunkel: .init(0x2B2B30), hell: .init(0xDCDCE0)),
        "rand-hover": .init(dunkel: .init(0x55555E), hell: .init(0xA0A0A8)),
        "akzent": .init(dunkel: .init(0xF5F5F6), hell: .init(0x0C0C0E)),
        "knopf": .init(dunkel: .init(0xF5F5F6), hell: .init(0x0C0C0E)),
        "knopf-text": .init(dunkel: .init(0x0C0C0E), hell: .init(0xFFFFFF)),
        "feld-rand": .init(dunkel: .init(0x6E6E78), hell: .init(0x85858F)),
        "kopf-bg": .init(dunkel: .init(0x0C0C0E, deckkraft: 0.78), hell: .init(0xF6F6F7, deckkraft: 0.8)),
        "gut": .init(dunkel: .init(0x5FD68A), hell: .init(0x1A6E2F)),
        "gefahr": .init(dunkel: .init(0xFF8A80), hell: .init(0xB3261E)),
    ]

    public static func farbe(_ name: String) -> Farbpaar {
        guard let f = farben[name] else { preconditionFailure("unbekanntes Token \(name)") }
        return f
    }

    // Sizes in points (1rem = 16 px).
    public static let radius: Double = 10
    public static let radiusKarte: Double = 18
    public static let tippflaeche: Double = 44
    public static let feldPolsterWaagrecht: Double = 12
    public static let feldPolsterSenkrecht: Double = 9.6
    public static let knopfPolsterWaagrecht: Double = 17.6
    public static let knopfPolsterSenkrecht: Double = 8.8
    public static let kartePolsterWaagrecht: Double = 19.2
    public static let kartePolsterSenkrecht: Double = 17.6
    /// Max. content width (`--breite` 46rem) – matters on large phones in landscape only.
    public static let breite: Double = 736

    /// Spacing scale (.25rem steps used in the CSS).
    public enum Abstand {
        public static let xs: Double = 4
        public static let s: Double = 8
        public static let m: Double = 16
        public static let l: Double = 24
        public static let xl: Double = 36
    }

    /// Letter spacing of the headings in em (h1 -.03em, h2 .12em uppercase).
    public static let laufweiteH1: Double = -0.03
    public static let laufweiteH2: Double = 0.12
    /// Disabled primary button opacity.
    public static let deckkraftInaktiv: Double = 0.72
}
