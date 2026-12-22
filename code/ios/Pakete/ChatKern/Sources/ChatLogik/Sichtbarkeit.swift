import Foundation
import Observation

/// Who a screenshot concerns (AE-20): views report what is on screen; on a screenshot an open
/// chat wins („Chat mit …“), otherwise every chat whose row is visible in the shown list.
@MainActor
@Observable
public final class Sichtbarkeit {
    public struct Ziel: Equatable, Sendable {
        public let gruppen: [String]
        public let beschreibung: String
    }

    private var chat: (gruppe: String, beschreibung: String)?
    private var zeilen: [String: String] = [:]
    private var liste = "Kontaktliste"

    public init() {}

    /// Description of an open chat: „Chat mit anna“ / „Gruppe Familie“.
    public static func chatBeschreibung(titel: String, gruppe istGruppe: Bool) -> String {
        istGruppe ? "Gruppe \(titel)" : "Chat mit \(titel)"
    }

    public func chatOffen(gruppe: String, titel: String, istGruppe: Bool) {
        chat = (gruppe, Self.chatBeschreibung(titel: titel, gruppe: istGruppe))
    }

    public func chatZu(gruppe: String) {
        if chat?.gruppe == gruppe { chat = nil }
    }

    /// A list row became visible; `liste` names the list („Chatliste“, „Kontaktliste“).
    public func zeileSichtbar(gruppe: String, liste: String) {
        zeilen[gruppe] = liste
        self.liste = liste
    }

    public func zeileWeg(gruppe: String) { zeilen[gruppe] = nil }

    /// Id of the chat on screen.
    public var offenerChat: String? { chat?.gruppe }

    public var ziel: Ziel? {
        if let c = chat { return Ziel(gruppen: [c.gruppe], beschreibung: c.beschreibung) }
        let gruppen = zeilen.filter { $0.value == liste }.keys.sorted()
        return gruppen.isEmpty ? nil : Ziel(gruppen: gruppen, beschreibung: liste)
    }
}
