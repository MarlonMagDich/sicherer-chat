import Foundation
import Klient
import Observation

/// Settings (port of Einstellungen.svelte + BA-19/20/21 additions): invites, Tor, emergency
/// passphrase, failed-attempt wipe, self-destruct defaults, passphrase, blocked accounts,
/// account deletion.
@MainActor
@Observable
public final class SicherheitsEinstellungen {
    public private(set) var name = ""
    public private(set) var einstellungen: Einstellungen?
    public private(set) var einladungen: Einladungen?
    public private(set) var neueEinladung: Einladung?
    public private(set) var notfall = false
    public private(set) var versuche: FehlversucheAnsicht?
    public private(set) var blockierte: [BlockiertAnsicht] = []
    public private(set) var laeuft = false
    public private(set) var fehler: String?
    public private(set) var meldung: String?
    public let klient: Klient

    public init(klient: Klient) { self.klient = klient }

    public static let loeschenNach: [(UInt32?, String)] = [
        (nil, "Aus"), (5, "Nach 5 Fehlversuchen"), (10, "Nach 10 Fehlversuchen"), (20, "Nach 20 Fehlversuchen"),
    ]

    /// Values are there; before that the views show skeleton tiles (AE-23).
    public private(set) var geladen = false
    public private(set) var einladungenGeladen = false
    /// Global switch „Lesebestätigungen“ (AE-23); `nil` until its value was read.
    public private(set) var quittungen: Bool?
    /// Why the switch is unavailable.
    public private(set) var quittungenFehler: String?
    /// A read is in flight; retry waits for it.
    public private(set) var quittungenLaedt = false
    private var quittungenSchreibt = false
    /// Counts finished writes: a read that began before one is outdated.
    private var quittungenStand = 0

    public func laden() async {
        name = (try? await klient.benutzername()) ?? ""
        einstellungen = try? await klient.einstellungen()
        notfall = (try? klient.notfallEingerichtet()) ?? false
        versuche = klient.fehlversuche()
        await quittungenLaden()
        blockierte = (try? await klient.blockierte()) ?? []
        geladen = true
    }

    /// Shows the new state at once; a failure reverts it.
    public func quittungenSetzen(_ an: Bool) async {
        guard !laeuft, let vorher = quittungen, an != vorher else { return }
        quittungen = an
        quittungenSchreibt = true
        let gespeichert = await ausfuehren {
            defer {
                quittungenSchreibt = false
                quittungenStand += 1
            }
            try await klient.quittungenSetzen(an: an)
        }
        if !gespeichert { quittungen = vorher }
    }

    /// A failed read never guesses a value; one already read stays. One read at a time, and none
    /// overwrites a newer write.
    public func quittungenLaden() async {
        guard !quittungenLaedt else { return }
        quittungenLaedt = true
        defer { quittungenLaedt = false }
        let stand = quittungenStand
        do {
            let wert = try await klient.quittungen()
            if !quittungenSchreibt, stand == quittungenStand { quittungen = wert }
            quittungenFehler = nil
        } catch {
            quittungenFehler = quittungen == nil
                ? Fehlertext.von(error, sonst: "Die Einstellung konnte nicht geladen werden.") : nil
        }
    }

    public func einladungenLaden() async {
        defer { einladungenGeladen = true }
        do {
            einladungen = try await klient.einladungen()
        } catch {
            fehler = Fehlertext.von(error, sonst: "Die offenen Einladungen konnten nicht geladen werden.")
        }
    }

    public func einladungLink(_ code: String) -> String { einladungslinkBauen(art: .konto, code: code) }

    /// Runs one settings action; true on success.
    @discardableResult
    public func ausfuehren(_ erfolg: String? = nil, sonst: String = "Das hat nicht geklappt. Bitte versuche es noch einmal.",
                           _ arbeit: () async throws -> Void) async -> Bool {
        guard !laeuft else { return false }
        laeuft = true
        fehler = nil
        meldung = nil
        defer { laeuft = false }
        do {
            try await arbeit()
            meldung = erfolg
            await laden()
            return true
        } catch {
            fehler = Fehlertext.von(error, sonst: sonst)
            return false
        }
    }

    public func einladungErstellen() async {
        await ausfuehren(sonst: "Die Einladung konnte nicht erstellt werden.") {
            neueEinladung = try await klient.einladungErstellen()
        }
        await einladungenLaden()
    }

    public func einladungZurueckziehen(_ e: Einladung) async {
        await ausfuehren(sonst: "Die Einladung konnte nicht zurückgezogen werden.") {
            try await klient.einladungZurueckziehen(id: e.id)
        }
        if neueEinladung?.id == e.id { neueEinladung = nil }
        await einladungenLaden()
    }

    public func loeschenNachSetzen(_ n: UInt32?) async {
        await ausfuehren { try await klient.fehlversucheLoeschenSetzen(anzahl: n) }
    }

    @discardableResult
    public func selbstloeschenSetzen(_ r: Regel) async -> Bool {
        guard var e = einstellungen else { return false }
        e.selbstloeschen = r
        return await ausfuehren { try await klient.einstellungenSetzen(e: e) }
    }

    /// Generated new passphrase with recall check (AE-19).
    public var neuePassphrase = PassphraseWahl()
    /// Generated new emergency passphrase with recall check (AE-19).
    public var neueNotfall = PassphraseWahl()

    /// Recall check passed → change to the generated passphrase; wrong answers show the words again.
    public func passphraseAendern(alt: String) async -> Bool {
        guard neuePassphrase.abfrageVollstaendig, !laeuft else { return false }
        guard neuePassphrase.bestanden else {
            meldung = nil
            fehler = PassphraseWahl.falsch
            neuePassphrase.zurueck()
            return false
        }
        let neu = neuePassphrase.vorschlag.text
        let ok = await ausfuehren("Passphrase geändert.", sonst: "Die Passphrase konnte nicht geändert werden.") {
            try await klient.passphraseAendern(alt: alt, neu: neu)
        }
        if ok { neuePassphrase = PassphraseWahl() }
        return ok
    }

    /// As [passphraseAendern] for the emergency passphrase (the core rejects the main passphrase).
    public func notfallSetzen(passphrase: String) async -> Bool {
        guard neueNotfall.abfrageVollstaendig, !laeuft else { return false }
        guard neueNotfall.bestanden else {
            meldung = nil
            fehler = PassphraseWahl.falsch
            neueNotfall.zurueck()
            return false
        }
        let notfall = neueNotfall.vorschlag.text
        let ok = await ausfuehren("Die Notfall-Passphrase ist eingerichtet.") {
            try await klient.notfallSetzen(passphrase: passphrase, notfall: notfall)
        }
        if ok { neueNotfall = PassphraseWahl() }
        return ok
    }

    public func notfallEntfernen() async {
        await ausfuehren("Die Notfall-Passphrase ist entfernt.") { try await klient.notfallEntfernen() }
    }

    public func blockierungAufheben(_ b: BlockiertAnsicht) async {
        await ausfuehren("\(b.name) ist freigegeben.") { try await klient.blockierungAufheben(identitaet: b.identitaet) }
    }

    public func kontoLoeschen() async -> Bool {
        await ausfuehren(sonst: "Das Konto konnte nicht gelöscht werden.") { try await klient.kontoLoeschen() }
    }
}

/// Own devices (port of Geraete.svelte): list, rename, remove (with remote wipe), add.
@MainActor
@Observable
public final class GeraeteModell {
    public enum Koppeln: Equatable { case aus, scannen, laeuft, fertig(String) }

    public private(set) var geraete: [GeraetAnsicht] = []
    public private(set) var geladen = false
    public private(set) var koppeln: Koppeln = .aus
    public private(set) var laeuft = false
    public private(set) var fehler: String?
    public private(set) var meldung: String?
    private let klient: Klient

    public init(klient: Klient) { self.klient = klient }

    public static func name(_ g: GeraetAnsicht) -> String { g.name.isEmpty ? "Unbenanntes Gerät" : g.name }

    public func laden() async {
        do {
            geraete = try await klient.geraete()
        } catch {
            fehler = Fehlertext.von(error)
        }
        geladen = true
    }

    public func umbenennen(_ g: GeraetAnsicht, _ name: String) async {
        await ausfuehren(nil) { try await self.klient.geraetUmbenennen(geraet: g.geraet, name: String(name.prefix(40))) }
    }

    /// Removes another device; it loses access at once and wipes itself at its next connection.
    public func entfernen(_ g: GeraetAnsicht) async {
        let n = g.name.isEmpty ? "Das Gerät" : g.name
        await ausfuehren("\(n) ist entfernt und kann keine neuen Nachrichten mehr lesen. Beim nächsten Verbinden löscht es alle Chat-Daten.") {
            try await self.klient.geraetEntfernen(id: g.id)
        }
    }

    public func scannenStarten() {
        fehler = nil
        meldung = nil
        koppeln = .scannen
    }

    public func abbrechen() { koppeln = .aus }

    /// Scanned pairing QR of the new device. Returns true to stop the camera.
    public func gescannt(_ text: String) async -> Bool {
        guard koppeln == .scannen else { return true }
        koppeln = .laeuft
        do {
            let neu = try await klient.geraetKoppeln(qr: text)
            koppeln = .fertig("Das neue Gerät ist verbunden und in allen Chats.")
            meldung = neu.name.isEmpty ? nil : "\(neu.name) ist verbunden."
            await laden()
        } catch {
            fehler = Fehlertext.von(error, sonst: "Das hat nicht geklappt. Bitte versuche es noch einmal.")
            koppeln = .scannen
        }
        return true
    }

    private func ausfuehren(_ erfolg: String?, _ arbeit: @escaping () async throws -> Void) async {
        guard !laeuft else { return }
        laeuft = true
        fehler = nil
        meldung = nil
        defer { laeuft = false }
        do {
            try await arbeit()
            meldung = erfolg
        } catch {
            fehler = Fehlertext.von(error, sonst: "Das hat nicht geklappt. Bitte versuche es noch einmal.")
        }
        await laden()
    }
}

/// Report received messages of a chat (port of Melden.svelte).
@MainActor
@Observable
public final class MeldenModell {
    public let gruppe: String
    public private(set) var titel = ""
    public private(set) var istKontakt = false
    public private(set) var empfangen: [NachrichtAnsicht] = []
    public private(set) var geladen = false
    public var gewaehlt: Set<String> = []
    public var grund: Meldegrund = .spam
    public var kommentar = ""
    public var auchBlockieren = true
    public private(set) var laeuft = false
    public private(set) var fehler: String?
    private let klient: Klient

    public init(klient: Klient, gruppe: String) {
        self.klient = klient
        self.gruppe = gruppe
    }

    public var zaehler: String { "\(gewaehlt.count) von höchstens 20 ausgewählt" }

    public func laden() async {
        let k = try? await klient.kontakte().first { $0.gruppe == gruppe }
        istKontakt = k != nil
        if let k { titel = k.name } else { titel = (try? await klient.gruppe(gruppe: gruppe))?.name ?? "" }
        let alle = (try? await klient.nachrichten(gruppe: gruppe)) ?? []
        empfangen = Array(alle.filter { !$0.eigen && !$0.einmal }.reversed().prefix(50))
        geladen = true
    }

    public func umschalten(_ id: String) {
        fehler = nil
        if gewaehlt.contains(id) {
            gewaehlt.remove(id)
        } else if gewaehlt.count >= 20 {
            fehler = "Du kannst höchstens 20 Nachrichten melden."
        } else {
            gewaehlt.insert(id)
        }
    }

    /// Returns the thank-you text on success.
    public func senden() async -> String? {
        guard !gewaehlt.isEmpty else {
            fehler = "Wähle mindestens eine Nachricht aus."
            return nil
        }
        laeuft = true
        fehler = nil
        defer { laeuft = false }
        do {
            try await klient.nachrichtenMelden(gruppe: gruppe, nachrichten: Array(gewaehlt), grund: grund,
                                               kommentar: String(kommentar.prefix(1000)))
            if istKontakt && auchBlockieren {
                try await klient.kontaktBlockieren(gruppe: gruppe)
                return "Danke für deine Meldung. \(titel) ist blockiert."
            }
            return "Danke für deine Meldung."
        } catch {
            fehler = Fehlertext.von(error, sonst: "Die Meldung konnte nicht gesendet werden. Bitte versuche es noch einmal.")
            return nil
        }
    }
}
