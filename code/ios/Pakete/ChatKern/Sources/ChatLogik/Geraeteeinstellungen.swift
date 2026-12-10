import Foundation
import Observation

/// Settings that belong to this device only (not synced with the account): the policy for
/// insecure (jailbroken) devices. Screen protection is always on (AE-16), not a setting. Kept in UserDefaults; nothing secret.
@MainActor
@Observable
public final class Geraeteeinstellungen {
    enum Schluessel {
        static let unsicher = "geraet.unsicher"
    }

    private let speicher: UserDefaults

    /// What happens on a device with signs of a jailbreak. Default: warn.
    public var unsicher: UnsicheresGeraet {
        didSet { speicher.set(unsicher.rawValue, forKey: Schluessel.unsicher) }
    }

    /// Result of the jailbreak checks at app start (App Attest availability + own checks).
    public let verdacht: Bool

    /// The start warning was confirmed in this launch.
    public var warnungBestaetigt = false

    public init(speicher: UserDefaults = .standard, verdacht: Bool = false) {
        self.speicher = speicher
        self.verdacht = verdacht
        speicher.removeObject(forKey: "geraet.bildschutz") // former setting (BA-23/T01)
        unsicher = speicher.string(forKey: Schluessel.unsicher).flatMap(UnsicheresGeraet.init(rawValue:)) ?? .warnen
    }

    /// Unlocking is refused: suspicious device and the user chose „nicht entsperren“.
    public var entsperrenGesperrt: Bool { verdacht && unsicher == .sperren }

    /// Show the start warning (once per launch, only when unlocking is still allowed).
    public var warnungZeigen: Bool { verdacht && unsicher == .warnen && !warnungBestaetigt }
}

/// Policy for devices with signs of a jailbreak (BA-23/T04).
public enum UnsicheresGeraet: String, CaseIterable, Sendable {
    case warnen
    case sperren
}

/// Honest texts of the jailbreak warning. A clean check proves nothing.
public enum Geraetewarnung {
    public static let titel = "Unsicheres Gerät"
    public static let grundsatz = "Auf gejailbreakten oder gerooteten Geräten kann die Verschlüsselung umgangen werden."
    public static let befund = "Sicherer Chat hat Hinweise darauf gefunden, dass dieses iPhone gejailbreakt ist. Andere Apps könnten dann deine Nachrichten und Schlüssel mitlesen."
    public static let ohneBefund = "Sicherer Chat hat keine Hinweise auf einen Jailbreak gefunden. Eine Garantie ist das nicht."
    public static let einstellung = "Auf unsicheren Geräten nicht entsperren"
    public static let einstellungText = "Ist die Einstellung an, lässt sich der Chat auf einem Gerät mit Hinweisen auf einen Jailbreak nicht mehr öffnen. Sonst erscheint beim Start eine Warnung."
    public static let gesperrt = "Du hast eingestellt, dass Sicherer Chat sich auf unsicheren Geräten nicht entsperren lässt. Auf diesem iPhone gibt es Hinweise auf einen Jailbreak. Dein Konto bleibt auf deinen anderen Geräten erhalten; die Daten auf diesem Gerät kannst du löschen."
}

/// What the screen protection shows, derived from scene state, recording and the setting.
public enum Bildschutz {
    public enum Zustand: Equatable {
        /// Content visible.
        case frei
        /// App inactive / in the app switcher: plain cover.
        case abgedeckt
        /// Screen is being recorded, mirrored or shared: cover with notice.
        case aufnahme
    }

    /// `ohneInhalt`: the lock screen shows no chat content, so the inactive cover is skipped there
    /// (FE-02: the Face ID prompt makes the app inactive and the cover flashed black).
    public static func zustand(an: Bool, aktiv: Bool, aufnahme: Bool, ohneInhalt: Bool = false) -> Zustand {
        guard an else { return .frei }
        if aufnahme { return .aufnahme }
        return aktiv || ohneInhalt ? .frei : .abgedeckt
    }

    public static let aufnahmeText = "Der Bildschirm wird aufgenommen oder geteilt. Solange das läuft, verdeckt Sicherer Chat deine Nachrichten."
    /// Notice after a screenshot; honest if this iOS version offers no protected layer.
    public static func bildschirmfotoText(geschuetzt: Bool) -> String {
        geschuetzt
            ? "Bildschirmfoto erkannt. Deine Nachrichten sind darauf nicht zu sehen. Ein Foto mit einem anderen Gerät kann Sicherer Chat aber nicht verhindern."
            : "Bildschirmfoto erkannt. Auf diesem iPhone kann Sicherer Chat Bildschirmfotos nicht blockieren – es liegt jetzt unverschlüsselt in deiner Fotomediathek."
    }
}
