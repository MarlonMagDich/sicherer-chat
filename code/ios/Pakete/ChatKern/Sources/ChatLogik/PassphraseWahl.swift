import Foundation
import Klient

/// New passphrase or emergency passphrase in the settings (AE-19): only generated ones, regenerate
/// as often as wanted, then the same recall check as in registration ([Abfrage]).
public struct PassphraseWahl {
    public private(set) var vorschlag: Vorschlag
    public private(set) var abfrage: Abfrage?
    public var antworten: [Int: String] = [:]

    public init() { self.init(vorschlag: passphraseErzeugen()) }

    public init(vorschlag: Vorschlag) { self.vorschlag = vorschlag }

    /// „Neue Wörter erzeugen“: unlimited, drops a started recall check.
    public mutating func neuErzeugen() {
        vorschlag = passphraseErzeugen()
        abfrage = nil
        antworten = [:]
    }

    /// „Weiter“: fresh questions for the current words.
    public mutating func zurAbfrage() {
        abfrage = Abfrage(vorschlag)
        antworten = [:]
    }

    /// „Wörter noch einmal zeigen“.
    public mutating func zurueck() { abfrage = nil }

    public var abfrageVollstaendig: Bool {
        guard let abfrage else { return false }
        return abfrage.fragen.allSatisfy { !(antworten[$0.id] ?? "").trimmingCharacters(in: .whitespaces).isEmpty }
    }

    public var bestanden: Bool { abfrage?.bestanden(antworten) ?? false }

    static let falsch = "Mindestens eine Antwort stimmt nicht. Schau dir die Wörter noch einmal an und speichere sie sicher."
}
