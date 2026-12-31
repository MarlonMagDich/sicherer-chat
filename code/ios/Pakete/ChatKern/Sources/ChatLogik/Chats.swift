import Foundation
import Klient
import Observation

/// What the chat list shows; exactly one of them (D-44).
public enum Listenanzeige: Sendable { case geruest, leer, zeilen }

/// Chat list. The app model owns it: loaded before the fetch, discarded on lock (BA-37).
@MainActor
@Observable
public final class Chatliste {
    public private(set) var chats: [Chatzeile] = []
    public private(set) var geladen = false
    public private(set) var fehler: String?
    /// Ids of muted chats/groups (BA-30): the row shows a muted bell.
    public private(set) var stumm: Set<String> = []
    private let klient: Klient

    public init(klient: Klient) { self.klient = klient }

    /// `abruf`: a full fetch runs (`AppModell.wirdAbgerufen`); without stored chats it may still bring some.
    public func anzeige(abruf: Bool) -> Listenanzeige {
        if !chats.isEmpty { return .zeilen }
        return !geladen || abruf ? .geruest : .leer
    }

    /// Both reads wait for the core's state lock, so nothing is shown until both are there. The
    /// chats come last: a read held back by a fetch then returns the state after it.
    public func laden() async {
        do {
            let s = try? await klient.stummeChats()
            let c = try await klient.chats().sorted { $0.aktivitaetMs > $1.aktivitaetMs }
            if let s { stumm = Set(s) }
            chats = c
            fehler = nil
        } catch {
            fehler = Fehlertext.von(error)
        }
        geladen = true
    }

    /// Pull-to-refresh: the texts stay visible meanwhile.
    public func aktualisieren() async {
        try? await klient.synchronisieren()
        await laden()
    }
}

/// One chat (port of Chat.svelte): messages, sending text/files (optionally one-time),
/// self-destruct rule, key-change banner, one-time view.
@MainActor
@Observable
public final class ChatModell {
    public let gruppe: String
    public private(set) var zeile: Chatzeile?
    public private(set) var nachrichten: [NachrichtAnsicht] = []
    public private(set) var regel: Regel?
    public private(set) var standardRegel: Regel?
    public private(set) var kontakt: KontaktAnsicht?
    public private(set) var gruppeInfo: GruppeAnsicht?
    public var entwurf = ""
    /// Next message as one-time message (T07).
    public var einmal = false
    /// Attachments or a voice message are being sent (texts go out in the background, `senden`).
    public private(set) var sendet = false
    public private(set) var fehler: String?
    /// Opened one-time content (shown full screen until closed).
    public private(set) var offen: (id: String, inhalt: EinmalInhalt)?

    /// Whether the history follows its end.
    public var ende = Verlaufsende()

    private let klient: Klient

    public init(klient: Klient, gruppe: String) {
        self.klient = klient
        self.gruppe = gruppe
    }

    /// Group: what tapping the sender of `n` offers; nil = nothing, also for former members.
    public func absenderAktion(_ n: NachrichtAnsicht) -> Mitgliedsaktion? {
        guard let id = n.absenderIdentitaet, let m = gruppeInfo?.mitglieder.first(where: { $0.identitaet == id }) else { return nil }
        return Mitgliedsaktion(m.stand)
    }

    public var istGruppe: Bool { zeile?.art == .gruppe }
    public var titel: String { zeile?.titel ?? kontakt?.name ?? gruppeInfo?.name ?? "" }
    public var schluesselGeaendert: Bool { kontakt?.zustand == .schluesselGeaendert }
    /// 1:1: device level of the contact (loaded once per chat screen).
    public private(set) var geraetestufe: Geraetestufe?
    /// Banner at the chat top (AE-20): unsafe contact device, missing screenshot protection.
    public var warnungen: [Chatwarnung] {
        Chatwarnungen.liste(istGruppe: istGruppe, titel: titel, stufe: geraetestufe,
                            ohneSchutz: zeile?.ohneBildschirmschutz ?? [])
    }
    public var beendet: Bool { zeile?.beendet ?? false }
    public var gestoert: Bool { (zeile?.gestoert ?? false) && !beendet }
    public var pausiert: Bool { (zeile?.pausiert ?? false) || schluesselGeaendert || gestoert }
    public var verlaesst: Bool { gruppeInfo?.verlassen ?? false }

    public var platzhalter: String {
        if gestoert { return "Chat gestört" }
        if verlaesst { return "Du verlässt die Gruppe" }
        if pausiert { return "Chat pausiert" }
        return "Nachricht schreiben"
    }

    public var sendenMoeglich: Bool {
        !pausiert && !beendet && !entwurf.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && entwurf.count <= Texte.maxText
    }

    public var regelKnopf: String {
        guard let r = regel ?? standardRegel else { return "Selbstlöschung" }
        return "Selbstlöschung: \(regelText(r: r))" + (regel == nil ? " (Standard)" : "")
    }

    /// The stored messages are there; before that the view shows skeleton bubbles (AE-23).
    public private(set) var geladen = false

    public func laden() async {
        defer { geladen = true }
        do {
            zeile = try await klient.chats().first { $0.gruppe == gruppe }
            nachrichten = try await klient.nachrichten(gruppe: gruppe)
            geladen = true
            regel = try await klient.chatRegel(gruppe: gruppe)
            standardRegel = try? await klient.einstellungen().selbstloeschen
            if zeile?.art == .gruppe {
                gruppeInfo = try? await klient.gruppe(gruppe: gruppe)
            } else {
                kontakt = try? await klient.kontakte().first { $0.gruppe == gruppe }
                if geraetestufe == nil, let k = kontakt {
                    geraetestufe = try? await klient.kontaktGeraetestufe(name: k.name)
                }
            }
            try? await klient.ansehen(gruppe: gruppe)
        } catch {
            fehler = Fehlertext.von(error)
        }
    }

    /// Shows the stored messages, fetches new ones from the server, then reloads.
    public func abholen() async {
        if !geladen { await laden() }
        try? await klient.abholen(gruppe: gruppe)
        await laden()
    }

    private var drossel = Tippdrossel()

    /// The draft changed (`tippt`: not empty) or the chat closes (false): typing signal (AE-23).
    /// Best effort: the core throttles it and drops it offline or with read receipts off.
    public func tippenMelden(_ tippt: Bool) {
        guard drossel.faellig(tippt: tippt) else { return }
        Task { [klient, gruppe] in try? await klient.tippen(gruppe: gruppe, tippt: tippt) }
    }

    public func senden() async {
        guard sendenMoeglich else { return }
        let text = entwurf.trimmingCharacters(in: .whitespacesAndNewlines)
        ende.gesendet()
        ausgang.append((Self.vorlaeufig(text: text, einmal: einmal), text))
        fehler = nil
        entwurf = ""
        einmal = false
        // One hand-over at a time keeps the order; a running one takes the new message along.
        guard !uebergabeLaeuft else { return }
        uebergabeLaeuft = true
        while let naechste = ausgang.first {
            do {
                let n = try await klient.sendenImHintergrund(gruppe: gruppe, text: naechste.text, einmal: naechste.ansicht.einmal)
                ausgang.removeFirst()
                if !nachrichten.contains(where: { $0.id == n.id }) { nachrichten.append(n) }
            } catch {
                // Refused before it was stored: back into the field, before anything typed since.
                ausgang.removeFirst()
                entwurf = entwurf.isEmpty ? naechste.text : naechste.text + "\n" + entwurf
                if naechste.ansicht.einmal { einmal = true }
                fehler = Fehlertext.von(error, sonst: "Die Nachricht konnte nicht gesendet werden.")
            }
        }
        uebergabeLaeuft = false
        await laden()
    }

    /// Texts on their way into the core (it may be busy with the network for a moment).
    private var ausgang: [(ansicht: NachrichtAnsicht, text: String)] = []
    private var uebergabeLaeuft = false

    /// Messages to show: the stored ones and, at once after „Senden“, those on their way (AE-23).
    public var anzeige: [NachrichtAnsicht] { nachrichten + ausgang.map(\.ansicht) }

    /// Not in the core yet: no menu, no deleting.
    public nonisolated static func istVorlaeufig(_ n: NachrichtAnsicht) -> Bool { n.id.hasPrefix("lokal-") }

    /// Bubble shown until the core has stored the message (one-time messages without their text).
    nonisolated static func vorlaeufig(text: String, einmal: Bool) -> NachrichtAnsicht {
        NachrichtAnsicht(id: "lokal-\(UUID().uuidString)", eigen: true, text: einmal ? "" : text,
                         zeitMs: UInt64(Date().timeIntervalSince1970 * 1000), zustand: .wirdGesendet, sendestatus: .sendet,
                         absender: nil, absenderIdentitaet: nil, absenderMarke: "", absenderWarnung: nil, datei: nil, einmal: einmal,
                         geoeffnet: false, geoeffnetVon: [], unbekannt: false, loeschtInMs: 0, system: false, systemart: nil)
    }

    /// „Erneut senden“ at a message that could not be sent (`Sendeanzeige.fehler`).
    public func erneutSenden(_ n: NachrichtAnsicht) async {
        fehler = nil
        do {
            try await klient.erneutSenden(gruppe: gruppe, nachricht: n.id)
            await laden()
        } catch {
            fehler = Fehlertext.von(error, sonst: "Die Nachricht konnte nicht gesendet werden.")
        }
    }

    /// Image or file, with the draft as caption.
    public func dateiSenden(name: String, typ: String, inhalt: Data, vorschau: String?) async {
        if let grund = Texte.dateiPruefen(UInt64(inhalt.count)) {
            fehler = grund
            return
        }
        let text = entwurf.trimmingCharacters(in: .whitespacesAndNewlines)
        let alsEinmal = einmal
        sendet = true
        fehler = nil
        defer { sendet = false }
        do {
            _ = try await klient.dateiSenden(
                gruppe: gruppe, datei: NeueDatei(name: name, typ: typ, inhalt: inhalt, vorschau: vorschau),
                text: text, einmal: alsEinmal)
            ende.gesendet()
            entwurf = ""
            einmal = false
            await laden()
        } catch {
            fehler = Fehlertext.von(error, sonst: "Die Datei konnte nicht gesendet werden.")
        }
    }

    /// Attachments waiting in the preview (R-35); nil = no preview open.
    public var auswahl: Anhangauswahl?

    /// Opens the preview with `neu` (or adds to an open one); einmal starts as in the composer.
    public func vorschauOeffnen(_ neu: [Auswahlanhang]) {
        guard !neu.isEmpty else { return }
        if auswahl == nil {
            auswahl = Anhangauswahl(anhaenge: neu, einmal: einmal)
        } else {
            auswahl?.hinzufuegen(neu)
        }
    }

    public func auswahlVerwerfen() { auswahl = nil }

    /// Sends the preview's attachments in one go (caption = draft, einmal from the preview).
    /// Returns true when sent; on refusal the preview stays open with the reason in `fehler`.
    @discardableResult
    public func auswahlSenden() async -> Bool {
        guard let a = auswahl, !a.anhaenge.isEmpty else { return false }
        if let grund = a.problem {
            fehler = grund
            return false
        }
        let text = entwurf.trimmingCharacters(in: .whitespacesAndNewlines)
        sendet = true
        fehler = nil
        defer { sendet = false }
        do {
            _ = try await klient.dateienSenden(
                gruppe: gruppe,
                dateien: a.anhaenge.map { NeueDatei(name: $0.name, typ: $0.typ, inhalt: $0.inhalt, vorschau: $0.vorschau) },
                text: text, einmal: a.einmal)
            ende.gesendet()
            auswahl = nil
            entwurf = ""
            einmal = false
            await laden()
            return true
        } catch {
            fehler = Fehlertext.von(error, sonst: "Die Anhänge konnten nicht gesendet werden.")
            return false
        }
    }

    /// Sends a recorded voice message (AAC in MP4, R-36) with the composer's einmal state.
    @discardableResult
    public func spracheSenden(_ daten: Data, sekunden: Int) async -> Bool {
        let alsEinmal = einmal
        sendet = true
        fehler = nil
        defer { sendet = false }
        do {
            _ = try await klient.sprachnachrichtSenden(
                gruppe: gruppe, inhalt: daten, typ: "audio/mp4",
                dauerS: UInt32(min(max(sekunden, 1), Texte.maxSprache)), einmal: alsEinmal)
            ende.gesendet()
            einmal = false
            await laden()
            return true
        } catch {
            fehler = Fehlertext.von(error, sonst: "Die Sprachnachricht konnte nicht gesendet werden.")
            return false
        }
    }

    public func dateiLaden(_ n: NachrichtAnsicht) async throws -> Data {
        try await klient.dateiLaden(gruppe: gruppe, nachricht: n.id)
    }

    public func regelSetzen(_ r: Regel?) async -> Bool {
        do {
            try await klient.chatRegelSetzen(gruppe: gruppe, regel: r)
            regel = try await klient.chatRegel(gruppe: gruppe)
            return true
        } catch {
            fehler = Fehlertext.von(error)
            return false
        }
    }

    public func schluesselBestaetigen() async {
        do {
            kontakt = try await klient.schluesselwechselBestaetigen(gruppe: gruppe)
            await laden()
        } catch {
            fehler = Fehlertext.von(error)
        }
    }

    // One-time view (T07).

    /// Placeholder text of a one-time message bubble.
    public nonisolated static func einmalText(_ n: NachrichtAnsicht) -> String {
        if n.eigen {
            if n.geoeffnetVon.isEmpty { return n.geoeffnet ? "Einmal-Nachricht – geöffnet" : "Einmal-Nachricht – noch nicht geöffnet" }
            return "Einmal-Nachricht – geöffnet von \(n.geoeffnetVon.joined(separator: ", "))"
        }
        return n.geoeffnet ? "Einmal-Nachricht – geöffnet" : "Einmal-Nachricht – antippen zum Öffnen"
    }

    public nonisolated static func einmalOeffenbar(_ n: NachrichtAnsicht) -> Bool { n.einmal && !n.eigen && !n.geoeffnet }

    public func einmalOeffnen(_ n: NachrichtAnsicht) async {
        guard Self.einmalOeffenbar(n) else { return }
        do {
            offen = (n.id, try await klient.einmalOeffnen(gruppe: gruppe, nachricht: n.id))
        } catch {
            fehler = Fehlertext.von(error)
        }
    }

    /// Closing deletes the content for good.
    public func einmalSchliessen() async {
        guard let o = offen else { return }
        offen = nil
        try? await klient.einmalSchliessen(gruppe: gruppe, nachricht: o.id)
        await laden()
    }

    /// Deletes an own message for everyone (AE-20, encrypted control message).
    @discardableResult
    public func fuerAlleLoeschen(_ n: NachrichtAnsicht) async -> Bool {
        guard n.eigen else { return false }
        do {
            try await klient.fuerAlleLoeschen(gruppe: gruppe, nachricht: n.id)
            await laden()
            return true
        } catch {
            fehler = Fehlertext.von(error, sonst: "Die Nachricht konnte nicht gelöscht werden.")
            return false
        }
    }
}
