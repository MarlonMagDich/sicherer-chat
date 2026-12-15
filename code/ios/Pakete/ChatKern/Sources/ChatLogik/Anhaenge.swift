import Foundation
import Klient

/// One attachment waiting in the preview before sending (AE-21).
public struct Auswahlanhang: Identifiable, Equatable {
    public let id: UUID
    public let name: String
    /// MIME type.
    public let typ: String
    public let inhalt: Data
    /// Thumbnail as data URL (≤ 12 000 characters) or nil.
    public let vorschau: String?

    public init(name: String, typ: String, inhalt: Data, vorschau: String?, id: UUID = UUID()) {
        self.id = id
        self.name = name
        self.typ = typ
        self.inhalt = inhalt
        self.vorschau = vorschau
    }

    public var istBild: Bool { Texte.istBild(typ) }
    public var groesse: UInt64 { UInt64(inhalt.count) }
}

/// Preview of picked images/files/camera photos (R-35): check, remove single items, toggle
/// einmal, then send all at once (≤ 25 MB together, checked by the klient core).
public struct Anhangauswahl: Equatable {
    public private(set) var anhaenge: [Auswahlanhang]
    public var einmal: Bool

    public init(anhaenge: [Auswahlanhang], einmal: Bool) {
        self.anhaenge = anhaenge
        self.einmal = einmal
    }

    public mutating func entfernen(_ id: UUID) {
        anhaenge.removeAll { $0.id == id }
    }

    public mutating func hinzufuegen(_ neu: [Auswahlanhang]) {
        anhaenge.append(contentsOf: neu)
    }

    public var gesamt: UInt64 { anhaenge.reduce(0) { $0 + $1.groesse } }

    /// German reason why this selection cannot be sent, or nil.
    public var problem: String? { anhaengePruefen(groessen: anhaenge.map(\.groesse)) }

    /// „3 Bilder · 4,2 MB“ / „1 Datei · 120 KB“.
    public var zusammenfassung: String {
        let n = anhaenge.count
        let alleBilder = anhaenge.allSatisfy(\.istBild)
        let wort = alleBilder ? (n == 1 ? "Bild" : "Bilder") : (n == 1 ? "Anhang" : "Anhänge")
        return "\(n) \(wort) · \(Texte.groesse(gesamt))"
    }

    public var sendbar: Bool { !anhaenge.isEmpty && problem == nil }
}
