import Foundation
import Klient
import Observation

/// Recall check of the passphrase (port of web/src/lib/abfrage.ts): two random word positions
/// plus the number, in random order; answers compared trimmed and case-insensitive.
public struct Abfrage: Equatable, Sendable {
    public struct Frage: Equatable, Sendable, Identifiable {
        public let id: Int
        public let text: String
        let antwort: String
    }

    public let fragen: [Frage]

    static let ordnungszahlen = ["erste", "zweite", "dritte", "vierte", "fünfte", "sechste", "siebte",
                                 "achte", "neunte", "zehnte", "elfte", "zwölfte"]

    public init(_ v: Vorschlag, woerter: Int = 2) {
        var r = SystemRandomNumberGenerator()
        self.init(v, woerter: woerter, zufall: &r)
    }

    init<R: RandomNumberGenerator>(_ v: Vorschlag, woerter: Int = 2, zufall: inout R) {
        let positionen = Array(v.woerter.indices.shuffled(using: &zufall).prefix(woerter))
        var f = positionen.map { i in
            Frage(id: i, text: "Was ist das \(Self.ordnungszahlen[min(i, Self.ordnungszahlen.count - 1)]) Wort?",
                  antwort: v.woerter[i])
        }
        let zahl = Frage(id: -1, text: "Welche Zahl ist enthalten?", antwort: v.zahl)
        f.insert(zahl, at: Int.random(in: 0...f.count, using: &zufall))
        fragen = f
    }

    public static func richtig(_ eingabe: String, _ antwort: String) -> Bool {
        eingabe.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() == antwort.lowercased()
    }

    /// All answers (by question id) correct; at least two questions.
    public func bestanden(_ antworten: [Int: String]) -> Bool {
        fragen.count >= 2 && fragen.allSatisfy { Self.richtig(antworten[$0.id] ?? "", $0.antwort) }
    }
}

/// Registration steps (port of Registrieren.svelte, BA-16 content): notification question →
/// notes → form (invite, name, generated passphrase) → recall check → account.
@MainActor
@Observable
public final class Registrierung {
    public enum Schritt: Equatable { case frage, hinweise, formular, abfrage }
    public enum NamePruefung: Equatable { case leer, ungueltig, pruefen, frei, vergeben, fehler(String) }

    public var schritt: Schritt = .frage
    public var einladung = ""
    public var name = "" {
        didSet { if name != oldValue { namePruefen() } }
    }
    public private(set) var namePruefung: NamePruefung = .leer
    public private(set) var vorschlag: Vorschlag
    public var verstanden = false
    public private(set) var abfrage: Abfrage?
    public var antworten: [Int: String] = [:]
    public private(set) var laeuft = false
    public private(set) var fehler: String?

    private let klient: Klient
    private var pruefAuftrag: Task<Void, Never>?

    /// Checks the waiting invite link now and returns its code; nil = expired (FE-15).
    private let linkAktuell: (@MainActor () -> String?)?

    public init(klient: Klient, einladung: String = "", linkAktuell: (@MainActor () -> String?)? = nil) {
        self.klient = klient
        self.linkAktuell = linkAktuell
        self.einladung = einladung
        ausLink = einladung.isEmpty ? nil : einladung
        vorschlag = passphraseErzeugen()
    }

    /// Code filled in from an invite link (FE-15).
    private var ausLink: String?

    /// The waiting invite link changed; nil = expired: its code leaves the field, a typed one stays.
    public func linkUebernehmen(_ code: String?) {
        if let code {
            einladung = code
        } else if let alt = ausLink, einladung == alt {
            einladung = ""
            if schritt == .abfrage, !laeuft { schritt = .formular }
        }
        ausLink = code
    }

    /// Before every step that uses the code: false = the code from the link expired and was removed.
    private func linkGilt() -> Bool {
        guard let linkAktuell, let alt = ausLink, einladung == alt else { return true }
        linkUebernehmen(linkAktuell())
        return ausLink != nil
    }

    public var nameNormal: String { name.trimmingCharacters(in: .whitespaces).lowercased() }

    public var nameInfo: (text: String, ton: Ton) {
        switch namePruefung {
        case .leer: return ("Unter diesem Namen finden dich deine Kontakte.", .leise)
        case .ungueltig: return ("3–32 Zeichen: Kleinbuchstaben, Ziffern, Punkt und Unterstrich.", .schlecht)
        case .pruefen: return ("Wird geprüft …", .leise)
        case .frei: return ("Verfügbar.", .gut)
        case .vergeben: return ("Schon vergeben.", .schlecht)
        case let .fehler(t): return (t.isEmpty ? "Prüfung nicht möglich." : t, .schlecht)
        }
    }

    public var weiterMoeglich: Bool {
        !laeuft && verstanden && nameGueltig(name: nameNormal) && namePruefung != .vergeben
            && !einladung.trimmingCharacters(in: .whitespaces).isEmpty
    }

    public var abfrageVollstaendig: Bool {
        guard let abfrage else { return false }
        return abfrage.fragen.allSatisfy { !(antworten[$0.id] ?? "").trimmingCharacters(in: .whitespaces).isEmpty }
    }

    public func neuerVorschlag() {
        vorschlag = passphraseErzeugen()
        verstanden = false
    }

    /// „Weiter“ in the form: fresh questions.
    public func zurAbfrage() {
        guard weiterMoeglich, linkGilt() else { return }
        fehler = nil
        abfrage = Abfrage(vorschlag)
        antworten = [:]
        schritt = .abfrage
    }

    /// „Passphrase noch einmal zeigen“.
    public func zurueckZumFormular() {
        schritt = .formular
    }

    /// „Prüfen und Konto erstellen“: true when the account exists (store unlocked).
    public func pruefenUndErstellen() async -> Bool {
        guard let abfrage, abfrageVollstaendig, !laeuft, linkGilt() else { return false }
        guard abfrage.bestanden(antworten) else {
            fehler = "Mindestens eine Antwort stimmt nicht. Schau dir deine Passphrase noch einmal an und speichere sie sicher."
            schritt = .formular
            return false
        }
        laeuft = true
        defer { laeuft = false }
        do {
            try await klient.registrieren(name: nameNormal, einladung: einladungNormal, passphrase: vorschlag.text)
            if var e = try? await klient.einstellungen() {
                e.einfuehrungOffen = true
                try? await klient.einstellungenSetzen(e: e)
            }
            return true
        } catch {
            if Fehlertext.code(error) == "vergeben" { namePruefung = .vergeben }
            fehler = Fehlertext.von(error, sonst: "Das Konto konnte nicht erstellt werden. Bitte erneut versuchen.")
            schritt = .formular
            return false
        }
    }

    /// Invite code from a pasted link (`…#einladung=CODE`) or the bare code.
    public var einladungNormal: String {
        let t = Codes.bereinigen(einladung)
        if let r = t.range(of: "#einladung=") { return String(t[r.upperBound...]) }
        return t
    }

    private func namePruefen() {
        pruefAuftrag?.cancel()
        let n = nameNormal
        if n.isEmpty { namePruefung = .leer; return }
        guard nameGueltig(name: n) else { namePruefung = .ungueltig; return }
        let code = einladungNormal
        guard !code.isEmpty else { namePruefung = .leer; return }
        namePruefung = .pruefen
        pruefAuftrag = Task { [klient] in
            try? await Task.sleep(nanoseconds: 400_000_000)
            guard !Task.isCancelled else { return }
            let ergebnis: NamePruefung
            do {
                ergebnis = try await klient.nameFrei(name: n, einladung: code) ? .frei : .vergeben
            } catch {
                ergebnis = .fehler(Fehlertext.von(error, sonst: ""))
            }
            guard !Task.isCancelled, n == self.nameNormal else { return }
            self.namePruefung = ergebnis
        }
    }

    /// Re-check after the invite changed.
    public func einladungGeaendert() { namePruefen() }
}

/// Colour role of an info line.
public enum Ton: Sendable { case leise, gut, schlecht }
