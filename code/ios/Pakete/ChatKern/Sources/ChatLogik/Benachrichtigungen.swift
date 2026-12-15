import Foundation
import Klient
import Observation

/// Notification settings of this device (BA-30, AE-21): on/off and the alert sound. Device-only
/// (each device has its own push subscription), kept in UserDefaults; nothing secret.
@MainActor
@Observable
public final class Benachrichtigungen {
    enum Schluessel {
        static let an = "benachrichtigungen.an"
        static let ton = "benachrichtigungen.ton"
    }

    private let speicher: UserDefaults

    /// Push notifications for this device. Default: on.
    public var an: Bool {
        didSet { speicher.set(an, forKey: Schluessel.an) }
    }

    /// Alert sound the server asks APNs to play. Default: own sound.
    public var ton: Benachrichtigungston {
        didSet { speicher.set(ton.rawValue, forKey: Schluessel.ton) }
    }

    public init(speicher: UserDefaults = .standard) {
        self.speicher = speicher
        an = speicher.object(forKey: Schluessel.an) as? Bool ?? true
        ton = speicher.string(forKey: Schluessel.ton).flatMap(Benachrichtigungston.init(rawValue:)) ?? .eigen
    }
}

/// Alert sound of a notification; `rawValue` is the value the core sends to the server.
public enum Benachrichtigungston: String, CaseIterable, Sendable, Identifiable {
    case eigen
    case standard
    case aus

    public var id: String { rawValue }

    public var titel: String {
        switch self {
        case .eigen: "Eigener Ton"
        case .standard: "Standardton"
        case .aus: "Kein Ton"
        }
    }
}

/// Texts of the notification settings screen.
public enum Benachrichtigungstexte {
    public static let titel = "Benachrichtigungen"
    public static let erklaerung = "Benachrichtigungen zeigen nie, wer geschrieben hat oder was. Sie sagen nur „Neue Nachricht“."
    public static let verweigert = "Mitteilungen sind in den iPhone-Einstellungen ausgeschaltet."
    public static let einstellungenOeffnen = "iPhone-Einstellungen öffnen"
    public static let ton = "Ton"
    public static let vibration = "Ob das iPhone dabei vibriert, legst du in den iPhone-Einstellungen unter „Töne & Haptik“ fest."
    public static let stumm = "Stummschalten"
    public static let stummText = "Für diesen Chat bekommst du keine Benachrichtigungen mehr. Das gilt auf allen deinen Geräten."
    public static let stummGruppeText = "Für diese Gruppe bekommst du keine Benachrichtigungen mehr. Das gilt auf allen deinen Geräten."
}

/// Mute state of one chat or group (BA-30): synced to all own devices by the core; the server
/// then no longer wakes this device for the chat.
@MainActor
@Observable
public final class Stummschaltung {
    public let gruppe: String
    public private(set) var stumm = false
    public private(set) var geladen = false
    public private(set) var laeuft = false
    public private(set) var fehler: String?
    private let klient: Klient

    public init(klient: Klient, gruppe: String) {
        self.klient = klient
        self.gruppe = gruppe
    }

    public func laden() async {
        do {
            stumm = try await klient.stummeChats().contains(gruppe)
            fehler = nil
        } catch {
            fehler = Fehlertext.von(error)
        }
        geladen = true
    }

    /// Mutes or unmutes; shows the new state at once and reverts it on failure.
    public func setzen(_ an: Bool) async {
        guard !laeuft, an != stumm else { return }
        laeuft = true
        defer { laeuft = false }
        let vorher = stumm
        stumm = an
        do {
            try await klient.chatStummSetzen(gruppe: gruppe, an: an)
            fehler = nil
        } catch {
            stumm = vorher
            fehler = Fehlertext.von(error)
        }
    }
}
