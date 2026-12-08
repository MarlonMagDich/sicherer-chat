import Foundation
import Observation

/// Settings that belong to this device only (not synced with the account): screen protection
/// and the policy for insecure (jailbroken) devices. Kept in UserDefaults; nothing secret.
@MainActor
@Observable
public final class Geraeteeinstellungen {
    enum Schluessel {
        static let bildschutz = "geraet.bildschutz"
    }

    private let speicher: UserDefaults

    /// Cover the content in the app switcher and while the screen is recorded or mirrored.
    /// Default: on.
    public var bildschutz: Bool {
        didSet { speicher.set(bildschutz, forKey: Schluessel.bildschutz) }
    }

    public init(speicher: UserDefaults = .standard) {
        self.speicher = speicher
        bildschutz = speicher.object(forKey: Schluessel.bildschutz) as? Bool ?? true
    }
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

    public static func zustand(an: Bool, aktiv: Bool, aufnahme: Bool) -> Zustand {
        guard an else { return .frei }
        if aufnahme { return .aufnahme }
        return aktiv ? .frei : .abgedeckt
    }

    public static let aufnahmeText = "Der Bildschirm wird aufgenommen oder geteilt. Solange das läuft, verdeckt Sicherer Chat deine Nachrichten."
    public static let bildschirmfotoText = "Bildschirmfoto erkannt. Es liegt jetzt unverschlüsselt in deiner Fotomediathek – Sicherer Chat kann das nicht verhindern."
}
