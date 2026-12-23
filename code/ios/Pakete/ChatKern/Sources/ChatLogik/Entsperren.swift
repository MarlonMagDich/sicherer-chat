import Foundation
import Klient
import Observation

/// Lock screen (port of Entsperren.svelte + BA-18/19 unlock ways): Face ID (device key),
/// passkey (PRF) or passphrase; waiting time after failed attempts.
@MainActor
@Observable
public final class Entsperren {
    public var passphrase = ""
    public private(set) var wege: [Entsperrweg] = []
    public private(set) var laeuft = false
    public private(set) var fehler: String?
    /// Unlocked; the screen shows „Chats werden geöffnet …“ until the app switches (FE-02: the
    /// unlock buttons must not reappear after a successful Face ID scan).
    public private(set) var geoeffnet = false
    public private(set) var versuche: FehlversucheAnsicht?
    /// Until when the core refuses attempts.
    public private(set) var wartenBis: Date?

    private let klient: Klient

    public init(klient: Klient) {
        self.klient = klient
        laden()
    }

    public var mitGeraet: Bool { wege.contains { $0.art == .plattform } }
    public var mitPasskey: Bool { wege.contains { $0.art == .passkey } }

    public func laden() {
        wege = (try? klient.entsperrwege()) ?? []
        let v = klient.fehlversuche()
        versuche = v
        wartenBis = v.wartenMs > 0 ? Date().addingTimeInterval(Double(v.wartenMs) / 1000) : nil
    }

    public func wartet(_ jetzt: Date = Date()) -> Bool { (wartenBis ?? .distantPast) > jetzt }

    /// „Bitte warte noch 30 Sekunden.“
    public func warteText(_ jetzt: Date = Date()) -> String? {
        guard let bis = wartenBis, bis > jetzt else { return nil }
        let s = Int(bis.timeIntervalSince(jetzt).rounded(.up))
        if s < 60 { return s == 1 ? "Bitte warte noch 1 Sekunde." : "Bitte warte noch \(s) Sekunden." }
        let m = (s + 59) / 60
        return m == 1 ? "Bitte warte noch 1 Minute." : "Bitte warte noch \(m) Minuten."
    }

    public enum Weg { case geraet, passkey, passphrase }

    private var gefragt = false

    /// Whether to show the biometric prompt by itself now (AE-23): once per lock screen, only when
    /// set up, and not right after the user locked the app.
    public func startabfrage(selbstGesperrt: Bool) -> Bool {
        guard !gefragt, !selbstGesperrt, mitGeraet, !laeuft, !geoeffnet, !wartet() else { return false }
        gefragt = true
        return true
    }

    /// Really left the app (not the short inactivity the prompt itself causes): ask again on return.
    public func verlassen() { if !laeuft { gefragt = false } }

    /// One unlock attempt; true when the store is open.
    public func versuchen(_ weg: Weg) async -> Bool {
        guard !laeuft, !geoeffnet, !wartet() else { return false }
        if weg == .passphrase && passphrase.isEmpty { return false }
        laeuft = true
        fehler = nil
        defer { laeuft = false }
        do {
            switch weg {
            case .geraet: try await klient.entsperrenMitGeraet()
            case .passkey: try await klient.entsperrenMitPasskey()
            case .passphrase: try await klient.entsperrenMitPassphrase(passphrase: passphrase)
            }
            passphrase = ""
            geoeffnet = true
            return true
        } catch {
            let t = Fehlertext.von(error, sonst: "Entsperren nicht möglich. Bitte erneut versuchen.")
            // A cancelled biometric prompt is no error worth showing.
            fehler = t == "Entsperren abgebrochen." ? nil : t
            if weg == .passphrase { passphrase = "" }
            laden()
            return false
        }
    }
}

/// Unlock ways in the settings: add Face ID / passkey, remove, auto-lock.
@MainActor
@Observable
public final class Entsperrwege {
    public private(set) var wege: [Entsperrweg] = []
    public private(set) var einstellungen: Einstellungen?
    public private(set) var laeuft = false
    public private(set) var fehler: String?
    public private(set) var meldung: String?

    private let klient: Klient

    public init(klient: Klient) { self.klient = klient }

    public static let sperrzeiten: [(Sperrzeit, String)] = [
        (.sofort, "Sofort"), (.minute1, "1 Minute"), (.minuten5, "5 Minuten"), (.minuten15, "15 Minuten"),
    ]

    public var mitGeraet: Bool { wege.contains { $0.art == .plattform } }

    public func laden() async {
        wege = (try? klient.entsperrwege()) ?? []
        einstellungen = try? await klient.einstellungen()
    }

    public func sperrzeitSetzen(_ s: Sperrzeit) async {
        guard var e = einstellungen else { return }
        e.sperrzeit = s
        do {
            try await klient.einstellungenSetzen(e: e)
            einstellungen = e
        } catch {
            fehler = Fehlertext.von(error)
        }
    }

    /// `freigabe` asks the system for biometry first (AE-17: permission prompt and a first scan
    /// at setup, not at the first unlock); it returns nil when granted, "" when cancelled and a
    /// German error text otherwise.
    public func geraetEinrichten(freigabe: () async -> String? = { nil }) async {
        guard !laeuft else { return }
        fehler = nil
        meldung = nil
        laeuft = true
        let antwort = await freigabe()
        laeuft = false
        if let antwort {
            fehler = antwort.isEmpty ? nil : antwort
            return
        }
        await ausfuehren("Entsperren mit Face ID ist eingerichtet.") { try await self.klient.geraetEinrichten() }
    }

    public func passkeyHinzufuegen() async {
        await ausfuehren("Der Passkey ist eingerichtet.") { _ = try await self.klient.passkeyHinzufuegen(name: "Passkey") }
    }

    public func entfernen(_ w: Entsperrweg) async {
        await ausfuehren("Entfernt.") { try await self.klient.entsperrwegEntfernen(id: w.id) }
    }

    private func ausfuehren(_ erfolg: String, _ arbeit: @escaping () async throws -> Void) async {
        guard !laeuft else { return }
        laeuft = true
        fehler = nil
        meldung = nil
        defer { laeuft = false }
        do {
            try await arbeit()
            meldung = erfolg
        } catch {
            let t = Fehlertext.von(error)
            fehler = t == "Entsperren abgebrochen." ? nil : t
        }
        await laden()
    }

    /// Label of a way in the list.
    public static func name(_ w: Entsperrweg, biometrie: String) -> String {
        switch w.art {
        case .passphrase: return "Passphrase"
        case .plattform: return biometrie
        case .passkey: return w.name.isEmpty ? "Passkey" : w.name
        case .notfall: return "Notfall-Passphrase"
        }
    }
}
