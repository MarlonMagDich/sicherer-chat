import Foundation
import Klient
import Observation

/// Texts of the setting „Lesebestätigungen“ (AE-23, group hint AU-41).
public enum Quittungstexte {
    public static let titel = "Lesebestätigungen"
    public static let global = "Zeigt, ob eine Nachricht gelesen wurde und wer gerade tippt. Gilt für alle Chats ohne eigene Einstellung und auf allen deinen Geräten."
    public static let einzeln = "Wenn eine Seite sie ausschaltet, sieht keiner sie."
    public static let gruppe = "In Gruppen gehen Lesebestätigungen und „tippt“ verschlüsselt an alle Mitglieder gemeinsam – das ist viel schneller als einzeln an jedes. Wer sie ausschaltet, sendet keine und sieht die der anderen nicht; die anderen sehen sich weiter gegenseitig."
    public static let partnerAus = "Dein Kontakt hat Lesebestätigungen ausgeschaltet. Deshalb seht ihr beide keine."

    /// Choices of one chat: follow the global switch, on, off.
    public static func wahl(standard: Bool) -> [(Bool?, String)] {
        [(nil, standard ? "Standard (an)" : "Standard (aus)"), (true, "An"), (false, "Aus")]
    }
}

/// Read receipts of one chat or group (AE-23): own choice or the global switch.
@MainActor
@Observable
public final class Chatquittungen {
    public let gruppe: String
    public private(set) var einstellung: Quittungseinstellung?
    public private(set) var standard = true
    public private(set) var laeuft = false
    public private(set) var fehler: String?
    private let klient: Klient

    public init(klient: Klient, gruppe: String) {
        self.klient = klient
        self.gruppe = gruppe
    }

    public func laden() async {
        do {
            standard = try await klient.quittungen()
            einstellung = try await klient.chatQuittungen(gruppe: gruppe)
            fehler = nil
        } catch {
            fehler = Fehlertext.von(error)
        }
    }

    /// `nil` follows the global switch. Shows the new choice at once and reverts it on failure.
    public func setzen(_ wahl: Bool?) async {
        guard !laeuft, let vorher = einstellung, wahl != vorher.eigeneWahl else { return }
        laeuft = true
        defer { laeuft = false }
        einstellung = Quittungseinstellung(an: wahl ?? standard, eigeneWahl: wahl, partnerAus: vorher.partnerAus)
        do {
            try await klient.chatQuittungenSetzen(gruppe: gruppe, an: wahl)
            fehler = nil
        } catch {
            einstellung = vorher
            fehler = Fehlertext.von(error)
        }
    }
}
