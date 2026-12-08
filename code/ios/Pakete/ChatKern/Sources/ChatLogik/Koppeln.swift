import Foundation
import Klient
import Observation

/// New device joins an existing account (port of Koppeln.svelte): show QR → wait for the old
/// device → set this device's passphrase.
@MainActor
@Observable
public final class Koppeln {
    public enum Phase: Equatable { case code, abgelaufen, passphrase }

    public private(set) var phase: Phase = .code
    public private(set) var qr: String?
    public private(set) var gueltigBis: Date?
    public var passphrase = ""
    public var wiederholung = ""
    public var verstanden = false
    public private(set) var laeuft = false
    public private(set) var fehler: String?

    private let klient: Klient
    private var warten: Task<Void, Never>?

    public init(klient: Klient) { self.klient = klient }

    public var staerke: Staerke? { passphrase.isEmpty ? nil : passphraseStaerke(passphrase: passphrase) }

    public var staerkeText: String {
        staerke?.text ?? "Mindestens 12 Zeichen, am besten mehrere zufällige Wörter."
    }

    public var stimmtNichtUeberein: Bool { !wiederholung.isEmpty && wiederholung != passphrase }

    public var abschliessenMoeglich: Bool {
        !laeuft && (staerke?.stufe ?? 0) >= 2 && passphrase == wiederholung && verstanden
    }

    /// Shows a fresh code and waits for the existing device.
    public func starten() {
        warten?.cancel()
        fehler = nil
        phase = .code
        do {
            qr = try klient.kopplungStarten()
            gueltigBis = Date().addingTimeInterval(10 * 60)
        } catch {
            qr = nil
            fehler = Fehlertext.von(error, sonst: "Die Verbindung hat nicht geklappt. Bitte versuche es noch einmal.")
            return
        }
        warten = Task { [klient] in
            do {
                let gescannt = try await klient.kopplungAbwarten()
                guard !Task.isCancelled else { return }
                self.phase = gescannt ? .passphrase : .abgelaufen
            } catch {
                guard !Task.isCancelled else { return }
                self.fehler = Fehlertext.von(error, sonst: "Die Verbindung hat nicht geklappt. Bitte versuche es noch einmal.")
                self.phase = .abgelaufen
            }
        }
    }

    public func abbrechen() {
        warten?.cancel()
        klient.kopplungAbbrechen()
    }

    /// „Gerät verbinden“: true when this device is part of the account and unlocked.
    public func abschliessen() async -> Bool {
        guard abschliessenMoeglich else { return false }
        laeuft = true
        fehler = nil
        defer { laeuft = false }
        do {
            try await klient.kopplungAbschliessen(passphrase: passphrase)
            return true
        } catch {
            fehler = Fehlertext.von(error, sonst: "Die Verbindung hat nicht geklappt. Bitte versuche es noch einmal.")
            phase = .abgelaufen
            return false
        }
    }
}
