import Foundation
import Klient
import Observation

/// Contacts hub (port of Kontakte.svelte): list, search, requests, detail actions.
@MainActor
@Observable
public final class KontakteModell {
    public private(set) var kontakte: [KontaktAnsicht] = []
    public private(set) var anfragen: [AnfrageAnsicht] = []
    public private(set) var geladen = false
    public var suche = "" {
        didSet { if suche != oldValue { Task { await suchen() } } }
    }
    public private(set) var treffer: [KontaktAnsicht]?
    public private(set) var fehler: String?
    public private(set) var stufen: [String: Geraetestufe] = [:]

    public let klient: Klient

    public init(klient: Klient) { self.klient = klient }

    public var sichtbar: [KontaktAnsicht] { treffer ?? kontakte }

    public var anfragenText: String? {
        switch anfragen.count {
        case 0: return nil
        case 1: return "1 neue Kontaktanfrage"
        default: return "\(anfragen.count) neue Kontaktanfragen"
        }
    }

    public func laden() async {
        do {
            _ = try? await klient.eingangAbholen()
            kontakte = try await klient.schluesselPruefen().sorted { $0.name < $1.name }
            anfragen = try await klient.anfragen()
            fehler = nil
        } catch {
            fehler = Fehlertext.von(error)
        }
        geladen = true
        await suchen()
    }

    private func suchen() async {
        let t = suche.trimmingCharacters(in: .whitespaces)
        treffer = t.isEmpty ? nil : (try? await klient.kontakteSuchen(text: t))
    }

    /// Device level of a contact (T08), cached per name.
    public func stufe(_ name: String) async -> Geraetestufe? {
        if let s = stufen[name] { return s }
        guard let s = try? await klient.kontaktGeraetestufe(name: name) else { return nil }
        stufen[name] = s
        return s
    }

    public func kontakt(_ gruppe: String) -> KontaktAnsicht? { kontakte.first { $0.gruppe == gruppe } }

    /// Runs a contact action; nil on success, else the German error.
    public func aktion(_ arbeit: (Klient) async throws -> Void, sonst: String = "Das hat nicht geklappt.") async -> String? {
        do {
            try await arbeit(klient)
            await laden()
            return nil
        } catch {
            return Fehlertext.von(error, sonst: sonst)
        }
    }
}

/// Adding contacts: in person (QR), by name, by code; incoming requests.
@MainActor
@Observable
public final class KontaktHinzufuegen {
    public private(set) var eigenerQr: String?
    public private(set) var qrGueltigBis: Date?
    public private(set) var code: String?
    public private(set) var codeGueltigBis: Date?
    public private(set) var laeuft = false
    public private(set) var meldung: String?
    public private(set) var fehler: String?
    /// `fehler` is from creating a code, not from adding a contact: it belongs to that card.
    public private(set) var erstellt = false

    private let klient: Klient

    public init(klient: Klient) { self.klient = klient }

    private func start(erstellen: Bool = false) {
        laeuft = true
        erstellt = erstellen
        meldung = nil
        fehler = nil
    }

    public func qrErzeugen() async {
        do {
            eigenerQr = try await klient.eigenerKontaktQr()
            qrGueltigBis = Date().addingTimeInterval(15 * 60)
        } catch {
            fehler = Fehlertext.von(error)
        }
    }

    /// Scanned contact QR. Photo/screenshot → contact, but not verified.
    public func qrGescannt(_ text: String, ausFoto: Bool) async -> Bool {
        guard !laeuft else { return false }
        start()
        defer { laeuft = false }
        do {
            let k = try await klient.kontaktQrScannen(text: text, ausFoto: ausFoto)
            meldung = ausFoto && k.zustand != .verifiziert
                ? "\(k.name) ist jetzt ein Kontakt, aber nicht verifiziert: Ein Foto oder Screenshot des QR-Codes beweist nicht, dass ihr euch gegenübersteht. Vergleicht die Sicherheitsnummer, um zu verifizieren."
                : "\(k.name) ist jetzt ein verifizierter Kontakt."
            return true
        } catch {
            fehler = Fehlertext.von(error, sonst: "Das ist kein Kontakt-QR-Code von mmd. chat.")
            return false
        }
    }

    public func perName(_ eingabe: String) async {
        let n = eingabe.trimmingCharacters(in: .whitespaces).lowercased()
        guard !n.isEmpty, !laeuft else { return }
        start()
        defer { laeuft = false }
        do {
            let k = try await klient.kontaktAnfragen(name: n)
            meldung = "Anfrage an \(k.name) gesendet. \(k.name) steht schon in deinen Kontakten (unverifiziert)."
        } catch {
            fehler = Fehlertext.von(error, sonst: "Die Anfrage konnte nicht gesendet werden.")
        }
    }

    /// Any scanned QR code (FE-16): an invite link is redeemed and never verifies, everything
    /// else is read as the personal contact QR.
    public func gescannt(_ text: String, ausFoto: Bool, jetzt: Date = Date()) async -> Bool {
        guard !laeuft else { return false }
        guard let l = einladungslinkLesen(text: text) else { return await qrGescannt(text, ausFoto: ausFoto) }
        erstellt = false
        meldung = nil
        fehler = nil
        if l.art == .konto {
            fehler = "Diese Einladung ist für ein neues Konto. Auf diesem Gerät gibt es schon eins."
        } else if Double(l.ablaufMs) <= jetzt.timeIntervalSince1970 * 1000 {
            fehler = "Dieser Einladungscode ist abgelaufen. Bitte deinen Kontakt um einen neuen."
        } else if await codeEinloesen(l.code) {
            meldung = "\(meldung ?? "") Eine Einladung verifiziert nicht: Vergleicht dafür die Sicherheitsnummer."
            return true
        }
        return false
    }

    public func codeEinloesen(_ eingabe: String) async -> Bool {
        var c = Codes.bereinigen(eingabe)
        if let r = c.range(of: "#kontakt=") { c = String(c[r.upperBound...]) }
        guard !c.isEmpty, !laeuft else { return false }
        start()
        defer { laeuft = false }
        do {
            let k = try await klient.kontaktcodeEinloesen(code: c)
            meldung = "\(k.name) ist jetzt dein Kontakt."
            return true
        } catch {
            fehler = Fehlertext.von(error, sonst: "Der Code konnte nicht eingelöst werden.")
            return false
        }
    }

    public func codeErstellen() async {
        guard !laeuft else { return }
        start(erstellen: true)
        defer { laeuft = false }
        do {
            code = try await klient.kontaktcodeErstellen()
            codeGueltigBis = Date().addingTimeInterval(24 * 3600)
        } catch {
            fehler = Fehlertext.von(error, sonst: "Der Code konnte nicht erstellt werden.")
        }
    }

    public var codeLink: String? { code.map { einladungslinkBauen(art: .kontakt, code: $0) } }

    public func annehmen(_ a: AnfrageAnsicht) async {
        start()
        defer { laeuft = false }
        do {
            let k = try await klient.anfrageAnnehmen(gruppe: a.gruppe)
            meldung = "\(k.name) ist jetzt dein Kontakt."
        } catch {
            fehler = Fehlertext.von(error, sonst: "Das hat nicht geklappt.")
        }
    }

    public func ablehnen(_ a: AnfrageAnsicht) async {
        start()
        defer { laeuft = false }
        do {
            try await klient.anfrageAblehnen(gruppe: a.gruppe)
            meldung = "Anfrage von \(a.name) abgelehnt."
        } catch {
            fehler = Fehlertext.von(error, sonst: "Das hat nicht geklappt.")
        }
    }
}

/// Safety number of a contact (port of Sicherheitsnummer.svelte). Only a live camera scan
/// verifies; a photo never does.
@MainActor
@Observable
public final class SicherheitsnummerModell {
    public private(set) var ansicht: SicherheitsnummerAnsicht?
    public private(set) var meldung: String?
    public private(set) var fehler: String?
    public let gruppe: String
    public let name: String
    private let klient: Klient

    public init(klient: Klient, gruppe: String, name: String) {
        self.klient = klient
        self.gruppe = gruppe
        self.name = name
    }

    public func laden() async {
        do {
            ansicht = try await klient.sicherheitsnummer(gruppe: gruppe)
        } catch {
            fehler = Fehlertext.von(error, sonst: "Die Sicherheitsnummer konnte nicht berechnet werden.")
        }
    }

    /// Returns true when the scan is finished (stop the camera).
    public func gescannt(_ text: String, ausFoto: Bool) async -> Bool {
        meldung = nil
        fehler = nil
        if ausFoto {
            fehler = "Ein Foto oder Screenshot reicht zum Verifizieren nicht. Scanne den QR-Code mit der Kamera oder vergleicht die Ziffern."
            return false
        }
        do {
            switch try await klient.sicherheitsnummerScannen(gruppe: gruppe, text: text) {
            case .passt:
                meldung = "\(name) ist jetzt verifiziert."
                return true
            case .eigener:
                fehler = "Das ist dein eigener QR-Code. Scanne den QR-Code auf dem Gerät deines Kontakts."
            case .falsch:
                fehler = "Die Sicherheitsnummern stimmen nicht überein. Prüft, ob ihr den richtigen Kontakt vor euch habt."
            case .unbekannt:
                fehler = "Das ist kein Sicherheitsnummer-QR-Code von mmd. chat."
            }
        } catch {
            fehler = Fehlertext.von(error)
        }
        return false
    }

    public func alsVerifiziert() async -> Bool {
        do {
            _ = try await klient.alsVerifiziertMarkieren(gruppe: gruppe)
            meldung = "\(name) ist jetzt verifiziert."
            return true
        } catch {
            fehler = Fehlertext.von(error)
            return false
        }
    }
}

/// Group info and management (port of Gruppe.svelte / GruppeNeu.svelte).
@MainActor
@Observable
public final class GruppeModell {
    public private(set) var gruppe: GruppeAnsicht?
    public private(set) var laeuft = false
    public private(set) var fehler: String?
    public let id: String
    public let klient: Klient

    public init(klient: Klient, gruppe: String) {
        self.klient = klient
        id = gruppe
    }

    public var ichBinAdmin: Bool { gruppe?.admin ?? false }
    public var aktiv: Bool { !(gruppe?.verlassen ?? true) }
    public var einzigerAdmin: Bool {
        guard let g = gruppe, g.admin else { return false }
        return g.mitglieder.filter(\.admin).count == 1 && g.mitglieder.count > 1
    }

    public var mitgliederTitel: String {
        let n = gruppe?.mitglieder.count ?? 0
        return n == 1 ? "1 Mitglied" : "\(n) Mitglieder"
    }

    public func laden() async {
        do {
            gruppe = try await klient.gruppe(gruppe: id)
        } catch {
            fehler = Fehlertext.von(error)
        }
    }

    /// Runs a group action; true on success.
    public func aktion(_ arbeit: (Klient, String) async throws -> Void) async -> Bool {
        guard !laeuft else { return false }
        laeuft = true
        fehler = nil
        defer { laeuft = false }
        do {
            try await arbeit(klient, id)
            await laden()
            return true
        } catch {
            fehler = Fehlertext.von(error)
            return false
        }
    }
}

/// What tapping a group member offers (AE-28), in the member list and at the sender name.
public enum Mitgliedsaktion: Equatable, Sendable {
    case hinzufuegen, angefragt, annehmen, oeffnen

    /// nil = nothing to offer: self, blocked, or another account named like a contact.
    public init?(_ stand: Mitgliedsstand) {
        switch stand {
        case .keiner: self = .hinzufuegen
        case .angefragt: self = .angefragt
        case .fragtAn: self = .annehmen
        case .kontakt: self = .oeffnen
        case .selbst, .blockiert, .namensgleich: return nil
        }
    }

    public var text: String {
        switch self {
        case .hinzufuegen: return "Als Kontakt hinzufügen"
        case .angefragt: return "Angefragt"
        case .annehmen: return "Anfrage annehmen"
        case .oeffnen: return "Chat öffnen"
        }
    }
}

/// Requests and acceptances under way, by the member's identity: shared by every sheet, because
/// closing one does not stop its request.
@MainActor
@Observable
final class Mitgliedslaeufe {
    static let alle = Mitgliedslaeufe()
    var laufend: Set<String> = []
}

/// One group member as a possible contact (AE-28).
@MainActor
@Observable
public final class MitgliedModell {
    public private(set) var mitglied: MitgliedAnsicht?
    public var laeuft: Bool { Mitgliedslaeufe.alle.laufend.contains(identitaet) }
    public private(set) var meldung: String?
    public private(set) var fehler: String?
    private let klient: Klient
    private let gruppe: String
    private let identitaet: String

    public init(klient: Klient, gruppe: String, identitaet: String) {
        self.klient = klient
        self.gruppe = gruppe
        self.identitaet = identitaet
    }

    public var aktion: Mitgliedsaktion? { mitglied.flatMap { Mitgliedsaktion($0.stand) } }

    /// The server named another key than the group: shown as a warning, nothing was sent.
    /// The prefix is the start of the core's text (`beziehung/aufbau.rs`).
    public var warnung: Bool { fehler?.hasPrefix("Achtung:") ?? false }

    public func laden() async {
        do {
            mitglied = try await klient.gruppe(gruppe: gruppe).mitglieder.first { $0.identitaet == identitaet }
            if mitglied == nil { fehler = "Diese Person ist nicht mehr in der Gruppe." }
        } catch {
            fehler = Fehlertext.von(error)
        }
    }

    /// Runs the offered action; returns the chat to open, if that was it.
    public func ausfuehren() async -> String? {
        guard let m = mitglied else { return nil }
        switch m.stand {
        case let .kontakt(chat): return chat
        case .keiner:
            await lauf(m, "Anfrage an \(m.name) gesendet.") { _ = try await klient.mitgliedAnfragen(gruppe: gruppe, identitaet: identitaet) }
        case let .fragtAn(anfrage):
            await lauf(m, "\(m.name) ist jetzt dein Kontakt.") { _ = try await klient.anfrageAnnehmen(gruppe: anfrage) }
        case .angefragt, .selbst, .blockiert, .namensgleich: break
        }
        return nil
    }

    private func lauf(_ gesehen: MitgliedAnsicht, _ erfolg: String, _ arbeit: () async throws -> Void) async {
        guard Mitgliedslaeufe.alle.laufend.insert(identitaet).inserted else { return }
        defer { Mitgliedslaeufe.alle.laufend.remove(identitaet) }
        meldung = nil
        fehler = nil
        // Another sheet may have finished the same request meanwhile.
        await laden()
        guard fehler == nil, mitglied?.stand == gesehen.stand else { return }
        do {
            try await arbeit()
            await laden()
            meldung = erfolg
        } catch {
            await laden()
            fehler = Fehlertext.von(error)
        }
    }
}

/// New group or adding members: contact selection.
@MainActor
@Observable
public final class GruppeWahl {
    public var name = ""
    public private(set) var kontakte: [KontaktAnsicht] = []
    public var gewaehlt: Set<String> = []
    public var suche = ""
    public private(set) var laeuft = false
    public private(set) var fehler: String?
    public let bestehend: GruppeAnsicht?
    private let klient: Klient

    public init(klient: Klient, bestehend: GruppeAnsicht? = nil) {
        self.klient = klient
        self.bestehend = bestehend
    }

    public var frei: Int { Texte.maxMitglieder - (bestehend?.mitglieder.count ?? 1) }

    public var sichtbar: [KontaktAnsicht] {
        let t = suche.trimmingCharacters(in: .whitespaces).lowercased()
        return t.isEmpty ? kontakte : kontakte.filter { $0.name.lowercased().contains(t) }
    }

    /// Contacts are there; before that the view shows skeleton rows (AE-23).
    public private(set) var geladen = false

    public func laden() async {
        defer { geladen = true }
        let mitglieder = Set(bestehend?.mitglieder.map(\.name) ?? [])
        kontakte = ((try? await klient.kontakte()) ?? []).filter { !mitglieder.contains($0.name) }
            .sorted { $0.name < $1.name }
    }

    public func umschalten(_ k: KontaktAnsicht) {
        guard k.zustand != .schluesselGeaendert else { return }
        if gewaehlt.contains(k.gruppe) {
            gewaehlt.remove(k.gruppe)
        } else if gewaehlt.count < frei {
            gewaehlt.insert(k.gruppe)
        }
    }

    /// Returns the group id when done.
    public func ausfuehren() async -> String? {
        guard !gewaehlt.isEmpty else {
            fehler = "Wähle mindestens einen Kontakt aus."
            return nil
        }
        guard gewaehlt.count <= frei else {
            fehler = "Eine Gruppe hat höchstens 50 Mitglieder."
            return nil
        }
        laeuft = true
        fehler = nil
        defer { laeuft = false }
        do {
            if let b = bestehend {
                try await klient.gruppeMitgliederHinzufuegen(gruppe: b.gruppe, kontakte: Array(gewaehlt))
                return b.gruppe
            }
            let n = name.trimmingCharacters(in: .whitespaces)
            return try await klient.gruppeAnlegen(name: String(n.prefix(Texte.maxGruppenname)), kontakte: Array(gewaehlt)).gruppe
        } catch {
            fehler = Fehlertext.von(error)
            return nil
        }
    }
}
