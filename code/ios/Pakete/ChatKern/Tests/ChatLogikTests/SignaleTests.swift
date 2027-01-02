import Foundation
import Klient
import XCTest
@testable import ChatLogik

/// Core stand-in: answers only what these tests need; `freigeben` lets a held-back send finish.
private final class FalscherKlient: Klient, @unchecked Sendable {
    var wege: [Entsperrweg] = []
    var gespeichert: [NachrichtAnsicht] = []
    var sendeFehler = false
    var global = false
    var quittungenKaputt = false
    var lesungen = 0
    /// Holds reads back; they answer with the value from their start.
    var lesesperre = false
    var neuGeladen: [String] = []
    private var tor: AsyncStream<Void>.Continuation!
    private var warteschlange: AsyncStream<Void>.Iterator

    init() {
        var c: AsyncStream<Void>.Continuation!
        let s = AsyncStream<Void> { c = $0 }
        warteschlange = s.makeAsyncIterator()
        super.init(noHandle: NoHandle())
        tor = c
    }

    required init(unsafeFromHandle handle: UInt64) { fatalError("not used") }

    func freigeben() { tor.yield() }

    var ausgangsende = Ausgangsende.fertig
    var grenzen: [UInt32] = []
    override func hintergrund(hoechstensS: UInt32) async -> Ausgangsende {
        grenzen.append(hoechstensS)
        return ausgangsende
    }
    override func ausgangNachholen(hoechstensS: UInt32) async -> Ausgangsende {
        grenzen.append(hoechstensS)
        return ausgangsende
    }

    override func entsperrwege() throws -> [Entsperrweg] { wege }
    override func fehlversuche() -> FehlversucheAnsicht {
        FehlversucheAnsicht(anzahl: 0, wartenMs: 0, loeschenNach: nil, hinweis: "")
    }
    override func benutzername() async throws -> String { "anna" }
    override func einstellungen() async throws -> Einstellungen { throw CancellationError() }
    override func notfallEingerichtet() throws -> Bool { false }
    override func blockierte() async throws -> [BlockiertAnsicht] { [] }
    override func quittungen() async throws -> Bool {
        let wert = global
        lesungen += 1
        while lesesperre { try await Task.sleep(nanoseconds: 1_000_000) }
        if quittungenKaputt { throw CancellationError() }
        return wert
    }
    override func quittungenSetzen(an: Bool) async throws { global = an }
    var wahl: Bool?
    var partnerAus = false
    var chatLesungen = 0
    /// Holds reads (the first n) or the write of one chat back; reads answer with the value from their start.
    var chatLesesperre = 0
    var schreibsperre = false
    var schreibFehler = false
    override func chatQuittungen(gruppe: String) async throws -> Quittungseinstellung {
        let wert = Quittungseinstellung(an: wahl ?? global, eigeneWahl: wahl, partnerAus: partnerAus)
        chatLesungen += 1
        let nummer = chatLesungen
        while nummer <= chatLesesperre { try await Task.sleep(nanoseconds: 1_000_000) }
        return wert
    }
    override func chatQuittungenSetzen(gruppe: String, an: Bool?) async throws {
        while schreibsperre { try await Task.sleep(nanoseconds: 1_000_000) }
        if schreibFehler { throw CancellationError() }
        wahl = an
    }
    override func chatNeuLaden(gruppe: String) async throws { neuGeladen.append(gruppe) }
    var abrufe = 0
    var abrufsperre = false
    /// The next fetch fails (offline).
    var abrufFehler = false
    /// Stored chats; `neueChats` replace them when a fetch is done.
    var chatzeilen: [Chatzeile] = []
    var neueChats: [Chatzeile]?
    var stummgeschaltet: [String] = []
    /// Like the core's state lock: a fetch holds it, every read waits for it.
    private var gehalten = false
    override func synchronisieren() async throws {
        abrufe += 1
        gehalten = true
        defer { gehalten = false }
        while abrufsperre { try await Task.sleep(nanoseconds: 1_000_000) }
        if abrufFehler { throw CancellationError() }
        if let n = neueChats { chatzeilen = n }
    }
    private func frei() async throws { while gehalten { try await Task.sleep(nanoseconds: 1_000_000) } }
    /// Holds `chats()` back.
    var listensperre = false
    var listenlesungen = 0
    override func chats() async throws -> [Chatzeile] {
        try await frei()
        listenlesungen += 1
        while listensperre { try await Task.sleep(nanoseconds: 1_000_000) }
        return chatzeilen
    }
    override func stummeChats() async throws -> [String] { try await frei(); return stummgeschaltet }
    override func eingerichtet() -> Bool { true }
    override func nachrichten(gruppe: String) async throws -> [NachrichtAnsicht] { gespeichert }
    override func chatRegel(gruppe: String) async throws -> Regel { throw CancellationError() }
    var mitglieder: [MitgliedAnsicht] = []
    static func mitglied(_ name: String, _ stand: Mitgliedsstand) -> MitgliedAnsicht {
        MitgliedAnsicht(name: name, identitaet: name, admin: false, eigen: stand == .selbst, marke: "Gruppenmitglied",
                        zustand: .unverifiziert, warnung: nil, stand: stand, geraete: 1)
    }
    override func gruppe(gruppe: String) async throws -> GruppeAnsicht {
        GruppeAnsicht(gruppe: gruppe, name: "Runde", admin: false, mitglieder: mitglieder, verlassen: false, angelegtMs: 0)
    }
    /// Requests and acceptances, held back while `kontaktsperre`, failing with `kontaktFehler`.
    var kontaktAufrufe: [String] = []
    var kontaktsperre = false
    var kontaktFehler: KlientFehler?
    private func kontaktlauf(_ aufruf: String, _ identitaet: String, _ stand: Mitgliedsstand) async throws -> KontaktAnsicht {
        kontaktAufrufe.append(aufruf)
        while kontaktsperre { try await Task.sleep(nanoseconds: 1_000_000) }
        if let f = kontaktFehler { throw f }
        mitglieder = mitglieder.map { $0.identitaet == identitaet ? Self.mitglied($0.name, stand) : $0 }
        return KontaktAnsicht(name: identitaet, gruppe: "chat-\(identitaet)", zustand: .unverifiziert, weg: .name, angelegtMs: 0,
                              pausiert: false, geraete: 1, neuesGeraet: false)
    }
    override func mitgliedAnfragen(gruppe: String, identitaet: String) async throws -> KontaktAnsicht {
        try await kontaktlauf("anfragen \(gruppe) \(identitaet)", identitaet, .angefragt(chat: "chat-\(identitaet)"))
    }
    override func anfrageAnnehmen(gruppe: String) async throws -> KontaktAnsicht {
        let id = String(gruppe.dropFirst(2))
        return try await kontaktlauf("annehmen \(gruppe)", id, .kontakt(chat: "chat-\(id)"))
    }
    override func sendenImHintergrund(gruppe: String, text: String, einmal: Bool) async throws -> NachrichtAnsicht {
        _ = await warteschlange.next()
        if sendeFehler { throw CancellationError() }
        let n = SignaleTests.nachricht(id: "kern-\(gespeichert.count)", text: text, status: .sendet)
        gespeichert.append(n)
        return n
    }
}

/// Typing, ticks, pulsing, skeletons, start prompt (BA-34/T09).
final class SignaleTests: XCTestCase {
    static func nachricht(id: String = "n", text: String = "Hallo", status: Sendestatus?) -> NachrichtAnsicht {
        NachrichtAnsicht(id: id, eigen: status != nil, text: text, zeitMs: 1, zustand: nil, sendestatus: status,
                         absender: nil, absenderIdentitaet: nil, absenderMarke: "", absenderWarnung: nil, datei: nil, einmal: false,
                         geoeffnet: false, geoeffnetVon: [], unbekannt: false, loeschtInMs: 0, system: false, systemart: nil)
    }

    /// The history during the retry: at rest 1000 high, the visible part ends `abstand` above the end.
    @MainActor
    private final class Verlaufsprobe {
        var ende = Verlaufsende()
        var zuege = 0
        private var pausen = 0
        private var inhalt = 1000.0
        private var abstand = 0.0

        init(verfehltUm a: Double) {
            lage(abstand: 0)
            inhalt += a
            lage(abstand: a)
            ende.nachgezogen()
        }

        func lage(abstand a: Double) {
            abstand = a
            _ = ende.lage(versatz: inhalt - 600 - a, abstand: a, inhalt: inhalt)
        }

        /// The content grows below the visible part.
        func waechst(um d: Double) {
            inhalt += d
            lage(abstand: abstand + d)
        }

        /// `ziehen`: what the n-th move does (from 1); `pause`: what happens in the n-th pause.
        func nachfassen(ziehen: @MainActor (Int) -> Void, pause: @MainActor (Int) -> Void = { _ in }) async {
            await Verlaufsende.nachfassen(
                pause: { self.pausen += 1; pause(self.pausen) },
                verfehlt: { self.ende.verfehlt },
                ziehen: { self.zuege += 1; ziehen(self.zuege) })
            if !Task.isCancelled { XCTAssertEqual(pausen, Verlaufsende.pruefungen) }
        }
    }

    @MainActor
    func testNachfassenKommtAn() async {
        let v = Verlaufsprobe(verfehltUm: 66)
        XCTAssertTrue(v.ende.verfehlt, "the first move stopped short")
        await v.nachfassen(ziehen: { v.lage(abstand: $0 == 1 ? 20 : 0) })
        XCTAssertEqual(v.zuege, 2, "the second retry arrives, none after it")
        XCTAssertFalse(v.ende.verfehlt)
    }

    @MainActor
    func testNachfassenNachSpaeterAenderung() async {
        let v = Verlaufsprobe(verfehltUm: 66)
        await v.nachfassen(ziehen: { _ in v.lage(abstand: 0) }, pause: { if $0 == 3 { v.waechst(um: 30) } })
        XCTAssertEqual(v.zuege, 2, "once to arrive, once after the late change")
        XCTAssertFalse(v.ende.verfehlt)
    }

    @MainActor
    func testNachfassenNieGegenDenLeser() async {
        for (bis, folgt) in [(46.0, true), (300.0, false)] {
            let v = Verlaufsprobe(verfehltUm: 30)
            // The moves do not arrive, so only the reader can end them.
            await v.nachfassen(ziehen: { _ in }, pause: { if $0 == 2 { v.lage(abstand: bis) } })
            XCTAssertEqual(v.ende.folgt, folgt, "\(bis)")
            XCTAssertEqual(v.zuege, 2, "no move after the reader scrolled up to \(bis)")
        }
    }

    @MainActor
    func testNachfassenAbgebrochen() async {
        let v = Verlaufsprobe(verfehltUm: 66)
        let t = Task { @MainActor in
            withUnsafeCurrentTask { $0?.cancel() }
            await v.nachfassen(ziehen: { _ in })
        }
        await t.value
        XCTAssertEqual(v.zuege, 0)
    }

    func testVerlaufsende() {
        var e = Verlaufsende()
        XCTAssertTrue(e.folgt, "opening goes to the end")
        _ = e.lage(versatz: 0, abstand: 900, inhalt: 1000)
        XCTAssertTrue(e.folgt, "first layout is no scroll")
        _ = e.lage(versatz: 500, abstand: 400, inhalt: 1000)
        XCTAssertTrue(e.folgt, "on the way down")
        _ = e.lage(versatz: 900, abstand: 0, inhalt: 1000)
        _ = e.lage(versatz: 900, abstand: 80, inhalt: 1080)
        XCTAssertTrue(e.folgt, "new content below is no scroll")
        _ = e.lage(versatz: 980, abstand: 0, inhalt: 1080)
        _ = e.lage(versatz: 960, abstand: 20, inhalt: 1080)
        XCTAssertTrue(e.folgt, "within the tolerance")
        _ = e.lage(versatz: 700, abstand: 280, inhalt: 1080)
        XCTAssertFalse(e.folgt, "reading further up")
        _ = e.lage(versatz: 700, abstand: 360, inhalt: 1160)
        XCTAssertFalse(e.folgt)
        _ = e.lage(versatz: 1050, abstand: 10, inhalt: 1160)
        XCTAssertTrue(e.folgt, "back at the end")
        _ = e.lage(versatz: 300, abstand: 760, inhalt: 1160)
        e.gesendet()
        XCTAssertTrue(e.folgt, "own message")

        // Second try only if the first one did not arrive and the user did not move the history.
        var v = Verlaufsende()
        _ = v.lage(versatz: 900, abstand: 0, inhalt: 1000)
        XCTAssertFalse(v.verfehlt)
        _ = v.lage(versatz: 900, abstand: 66, inhalt: 1066)
        v.nachgezogen()
        XCTAssertTrue(v.verfehlt, "still short of the end")
        _ = v.lage(versatz: 966, abstand: 0, inhalt: 1066)
        XCTAssertFalse(v.verfehlt, "arrived")
        _ = v.lage(versatz: 950, abstand: 16, inhalt: 1066)
        XCTAssertTrue(v.folgt)
        XCTAssertFalse(v.verfehlt, "the user is dragging")
        v.nachgezogen()
        XCTAssertTrue(v.verfehlt)

        // Growth at the end is followed, whoever caused it, but only from the end.
        var w = Verlaufsende()
        XCTAssertFalse(w.lage(versatz: 0, abstand: 900, inhalt: 1000))
        XCTAssertFalse(w.lage(versatz: 900, abstand: 0, inhalt: 1000), "scrolled to the end")
        XCTAssertTrue(w.lage(versatz: 900, abstand: 91, inhalt: 1091), "sender names became buttons after opening")
        XCTAssertFalse(w.lage(versatz: 991, abstand: 0, inhalt: 1091))
        XCTAssertTrue(w.lage(versatz: 991, abstand: 16, inhalt: 1107), "typing label wraps to a second line")
        XCTAssertFalse(w.lage(versatz: 1007, abstand: 0, inhalt: 1107))
        XCTAssertFalse(w.lage(versatz: 1067, abstand: 0, inhalt: 1167), "rows above only got their real height")
        XCTAssertFalse(w.lage(versatz: 1067, abstand: 0, inhalt: 1150), "shorter")
        _ = w.lage(versatz: 900, abstand: 60, inhalt: 1060)
        XCTAssertTrue(w.folgt, "estimated rows became shorter: not scrolled by the user")
        _ = w.lage(versatz: 960, abstand: 90, inhalt: 1150)
        XCTAssertFalse(w.lage(versatz: 700, abstand: 350, inhalt: 1150), "reading further up")
        XCTAssertFalse(w.folgt)
        XCTAssertFalse(w.lage(versatz: 700, abstand: 400, inhalt: 1200), "stays in place")
    }

    func testTipppunkte() {
        XCTAssertEqual(Tipppunkte.hoehe(nach: 0, punkt: 0), 0, accuracy: 0.001)
        XCTAssertEqual(Tipppunkte.hoehe(nach: 0.3, punkt: 0), 1, accuracy: 0.001)
        XCTAssertEqual(Tipppunkte.hoehe(nach: 0.9, punkt: 0), 0, accuracy: 0.001, "rests for half the round")
        XCTAssertEqual(Tipppunkte.hoehe(nach: 1.2 * 0.41, punkt: 1), 1, accuracy: 0.001, "the second follows")
        XCTAssertGreaterThan(Tipppunkte.hoehe(nach: 0.12, punkt: 0), Tipppunkte.hoehe(nach: 0.12, punkt: 1))
    }

    /// AE-28: every member state, the calls behind it, no second request while one runs, warning on another key.
    @MainActor func testMitgliedAlsKontakt() async {
        let alle: [(String, Mitgliedsstand, String?)] = [
            ("ich", .selbst, nil), ("neu", .keiner, "Als Kontakt hinzufügen"), ("offen", .angefragt(chat: "c"), "Angefragt"),
            ("fragt", .fragtAn(anfrage: "a-fragt"), "Anfrage annehmen"), ("kontakt", .kontakt(chat: "c2"), "Chat öffnen"),
            ("blockiert", .blockiert, nil), ("doppelt", .namensgleich, nil),
        ]
        for (name, stand, text) in alle { XCTAssertEqual(Mitgliedsaktion(stand)?.text, text, name) }
        let k = FalscherKlient()
        k.mitglieder = alle.map { FalscherKlient.mitglied($0.0, $0.1) }
        let m = MitgliedModell(klient: k, gruppe: "g", identitaet: "neu")
        await m.laden()
        k.kontaktFehler = .Eingabe(text: "Achtung: Der Server nennt für neu andere Schlüssel als die Gruppe.")
        _ = await m.ausfuehren()
        XCTAssertTrue(m.warnung)
        XCTAssertEqual(m.aktion, .hinzufuegen)
        k.kontaktFehler = .Netzwerk(text: "Keine Verbindung.")
        _ = await m.ausfuehren()
        XCTAssertEqual(m.fehler, "Keine Verbindung.")
        XCTAssertFalse(m.warnung)

        k.kontaktFehler = nil
        k.kontaktAufrufe = []
        k.kontaktsperre = true
        let erste = Task { await m.ausfuehren() }
        while k.kontaktAufrufe.isEmpty { await Task.yield() }
        _ = await m.ausfuehren()
        k.kontaktsperre = false
        _ = await erste.value
        XCTAssertEqual(k.kontaktAufrufe, ["anfragen g neu"])
        XCTAssertEqual(m.meldung, "Anfrage an neu gesendet.")
        XCTAssertNil(m.fehler)
        XCTAssertEqual(m.aktion, .angefragt)

        // A second sheet opened while the first one's request is under way, also from another group.
        k.mitglieder = alle.map { FalscherKlient.mitglied($0.0, $0.1) }
        k.kontaktAufrufe = []
        k.kontaktsperre = true
        let alt = MitgliedModell(klient: k, gruppe: "g", identitaet: "neu")
        await alt.laden()
        let lauf = Task { await alt.ausfuehren() }
        while k.kontaktAufrufe.isEmpty { await Task.yield() }
        let neu = MitgliedModell(klient: k, gruppe: "h", identitaet: "neu")
        await neu.laden()
        XCTAssertTrue(neu.laeuft, "runs in every sheet")
        _ = await neu.ausfuehren()
        k.kontaktsperre = false
        _ = await lauf.value
        XCTAssertFalse(neu.laeuft)
        XCTAssertEqual(neu.aktion, .hinzufuegen, "not reloaded yet")
        _ = await neu.ausfuehren()
        XCTAssertEqual(k.kontaktAufrufe, ["anfragen g neu"], "one request in all")
        XCTAssertEqual(neu.aktion, .angefragt)

        let f = MitgliedModell(klient: k, gruppe: "g", identitaet: "fragt")
        await f.laden()
        let nichts = await f.ausfuehren()
        XCTAssertNil(nichts)
        XCTAssertEqual(k.kontaktAufrufe.last, "annehmen a-fragt")
        XCTAssertEqual(f.meldung, "fragt ist jetzt dein Kontakt.")
        let chat = await f.ausfuehren()
        XCTAssertEqual(chat, "chat-fragt")
    }

    func testTippdrossel() {
        var d = Tippdrossel()
        let t = ContinuousClock.now
        XCTAssertFalse(d.faellig(tippt: false, jetzt: t), "nothing typed yet")
        XCTAssertTrue(d.faellig(tippt: true, jetzt: t))
        XCTAssertFalse(d.faellig(tippt: true, jetzt: t + .milliseconds(500)))
        XCTAssertTrue(d.faellig(tippt: true, jetzt: t + .milliseconds(1100)))
        XCTAssertTrue(d.faellig(tippt: false, jetzt: t + .milliseconds(1200)), "stop goes out at once")
        XCTAssertFalse(d.faellig(tippt: false, jetzt: t + .seconds(9)))
    }

    func testTipptText() {
        XCTAssertNil(Texte.tippt([], gruppe: true))
        XCTAssertEqual(Texte.tippt(["jonas"], gruppe: false), "tippt…")
        XCTAssertEqual(Texte.tippt(["jonas"], gruppe: true), "jonas tippt…")
        XCTAssertEqual(Texte.tippt(["jonas", "mia"], gruppe: true), "jonas und mia tippen…")
        XCTAssertEqual(Texte.tippt(["a", "b", "c"], gruppe: true), "3 Personen tippen…")
    }

    func testHaken() {
        let erwartet: [(Sendestatus, String, Bool)] = [
            (.sendet, "Wird gesendet", true), (.gesendet, "Gesendet", false),
            (.gelesen, "Gelesen", false), (.fehler, "Nicht gesendet", false),
        ]
        for (status, text, pulsiert) in erwartet {
            let a = Sendeanzeige(Self.nachricht(status: status))
            XCTAssertEqual(a?.text, text)
            XCTAssertEqual(a?.pulsiert, pulsiert, text)
        }
        XCTAssertNil(Sendeanzeige(Self.nachricht(status: nil)), "received messages have no ticks")
    }

    func testPulsierenOhneBewegung() {
        XCTAssertEqual(Pulsieren.ziel(an: true, ruhig: false), Pulsieren.dunkel)
        XCTAssertEqual(Pulsieren.ziel(an: true, ruhig: true), Pulsieren.ruhend, "reduce motion: one fixed opacity")
        XCTAssertEqual(Pulsieren.ziel(an: false, ruhig: false), Pulsieren.hell)
        XCTAssertEqual(Pulsieren.ziel(an: false, ruhig: true), Pulsieren.hell)
        XCTAssertEqual(Pulsieren.deckkraft(nach: 0), Pulsieren.hell, accuracy: 0.001)
        XCTAssertEqual(Pulsieren.deckkraft(nach: Pulsieren.dauer), Pulsieren.dunkel, accuracy: 0.001)
        XCTAssertEqual(Pulsieren.deckkraft(nach: 2 * Pulsieren.dauer), Pulsieren.hell, accuracy: 0.001)
    }

    func testQuittungstexte() {
        XCTAssertEqual(Quittungstexte.wahl(standard: true).map(\.1), ["Standard (an)", "An", "Aus"])
        XCTAssertEqual(Quittungstexte.wahl(standard: false).map(\.1), ["Standard (aus)", "An", "Aus"])
        XCTAssertEqual(Quittungstexte.wahl(standard: true).map(\.0), [nil, true, false])
    }

    /// The message shows (pulsing) and the field is free while the core still holds the first one.
    @MainActor func testOptimistischSenden() async {
        let k = FalscherKlient()
        let chat = ChatModell(klient: k, gruppe: "g")
        chat.entwurf = "Eins"
        let eins = Task { await chat.senden() }
        await bis { chat.anzeige.count == 1 }
        XCTAssertEqual(chat.entwurf, "")
        XCTAssertTrue(ChatModell.istVorlaeufig(chat.anzeige[0]))
        XCTAssertEqual(Sendeanzeige(chat.anzeige[0])?.pulsiert, true)
        chat.entwurf = "Zwei"
        XCTAssertTrue(chat.sendenMoeglich, "the next message can be sent right away")
        await chat.senden()
        XCTAssertEqual(chat.anzeige.map(\.text), ["Eins", "Zwei"])
        k.freigeben()
        k.freigeben()
        await eins.value
        XCTAssertEqual(chat.anzeige.map(\.id), ["kern-0", "kern-1"], "in order, no doubles")
        XCTAssertEqual(chat.anzeige.map(\.text), ["Eins", "Zwei"])
    }

    /// Refused by the core: the text returns to the field, before anything typed since.
    @MainActor func testAbgelehntKommtZurueck() async {
        let k = FalscherKlient()
        k.sendeFehler = true
        let chat = ChatModell(klient: k, gruppe: "g")
        chat.entwurf = "Eins"
        let t = Task { await chat.senden() }
        await bis { chat.anzeige.count == 1 }
        chat.entwurf = "danach"
        k.freigeben()
        await t.value
        XCTAssertEqual(chat.entwurf, "Eins\ndanach")
        XCTAssertTrue(chat.anzeige.isEmpty)
        XCTAssertNotNil(chat.fehler)
    }

    /// AE-23: Face ID by itself once per lock screen, only when set up, not after „Jetzt sperren“.
    @MainActor func testStartabfrage() async {
        let k = FalscherKlient()
        XCTAssertFalse(Entsperren(klient: k).startabfrage(selbstGesperrt: false), "not set up")
        k.wege = [Entsperrweg(id: "1", art: .plattform, name: "")]
        let e = Entsperren(klient: k)
        XCTAssertFalse(e.startabfrage(selbstGesperrt: true))
        XCTAssertTrue(e.startabfrage(selbstGesperrt: false))
        XCTAssertFalse(e.startabfrage(selbstGesperrt: false), "a cancelled prompt does not come back by itself")
        e.verlassen()
        XCTAssertTrue(e.startabfrage(selbstGesperrt: false), "again after leaving the app")
    }

    /// An event of another chat right after must not hide the change of the open one.
    @MainActor func testChatStaende() async {
        let a = AppModell(konfiguration: .init(server: "http://127.0.0.1:9", onion: nil,
                                               verzeichnis: FileManager.default.temporaryDirectory))
        a.meldenChat("offen")
        a.meldenChat("anderer")
        XCTAssertEqual(a.chatStaende["offen"], 1)
        a.meldenChat("offen")
        XCTAssertEqual(a.chatStaende["offen"], 2)
        XCTAssertEqual(a.chatStaende["anderer"], 1)
    }

    /// A failed first read shows an error instead of „on“; a value already read survives a failed reload.
    @MainActor func testQuittungenGlobal() async {
        let k = FalscherKlient()
        k.quittungenKaputt = true
        let m = SicherheitsEinstellungen(klient: k)
        await m.laden()
        XCTAssertTrue(m.geladen)
        XCTAssertNil(m.quittungen)
        XCTAssertNotNil(m.quittungenFehler)
        await m.quittungenSetzen(true)
        XCTAssertFalse(k.global, "unknown value cannot be switched")
        k.quittungenKaputt = false
        await m.quittungenLaden()
        XCTAssertEqual(m.quittungen, false)
        XCTAssertNil(m.quittungenFehler)
        k.quittungenKaputt = true
        await m.laden()
        XCTAssertEqual(m.quittungen, false)
        XCTAssertNil(m.quittungenFehler)
    }

    /// A second tap on „Erneut versuchen“ starts no second read; a slow read never undoes a newer choice.
    @MainActor func testQuittungenUeberlappend() async {
        let k = FalscherKlient()
        k.lesesperre = true
        let m = SicherheitsEinstellungen(klient: k)
        let erste = Task { await m.quittungenLaden() }
        await bis { k.lesungen == 1 }
        XCTAssertTrue(m.quittungenLaedt)
        // The first read is still held back: the second call has to return on its own.
        var zweiteFertig = false
        let zweite = Task { await m.quittungenLaden(); zweiteFertig = true }
        await bis { zweiteFertig }
        XCTAssertEqual(k.lesungen, 1)
        k.lesesperre = false
        await erste.value
        await zweite.value
        XCTAssertFalse(m.quittungenLaedt)
        XCTAssertEqual(m.quittungen, false)

        k.lesesperre = true
        let alte = Task { await m.quittungenLaden() }
        await bis { k.lesungen == 2 }
        let schreiben = Task { await m.quittungenSetzen(true) }
        await bis { k.global && !m.laeuft }
        XCTAssertEqual(m.quittungen, true)
        k.lesesperre = false
        await alte.value
        await schreiben.value
        XCTAssertEqual(m.quittungen, true, "outdated read is dropped")
    }

    /// A refresh of one chat's setting that began before a save finished never undoes the new choice.
    @MainActor func testQuittungenJeChatUeberlappend() async {
        let k = FalscherKlient()
        let m = Chatquittungen(klient: k, gruppe: "g")
        await m.laden()
        XCTAssertNil(m.einstellung?.eigeneWahl)

        // The refresh ends after the save.
        k.chatLesesperre = 2
        let alte = Task { await m.laden() }
        await bis { k.chatLesungen == 2 }
        k.partnerAus = true
        await m.setzen(true)
        XCTAssertEqual(m.einstellung, Quittungseinstellung(an: true, eigeneWahl: true, partnerAus: true),
                       "saved choice, refresh repeated")
        k.chatLesesperre = 0
        await alte.value
        XCTAssertEqual(m.einstellung?.eigeneWahl, true, "outdated read is dropped")

        // The refresh ends while the save is still running.
        k.schreibsperre = true
        let schreiben = Task { await m.setzen(false) }
        await bis { m.laeuft }
        await m.laden()
        XCTAssertEqual(m.einstellung?.eigeneWahl, false, "read during the save is dropped")
        k.partnerAus = false
        k.schreibsperre = false
        await schreiben.value
        XCTAssertEqual(m.einstellung, Quittungseinstellung(an: false, eigeneWahl: false, partnerAus: false))
    }

    /// The error of a failed save stays through its repeated refresh, but never returns after a later save.
    @MainActor func testQuittungenJeChatAlterFehler() async {
        let k = FalscherKlient()
        let m = Chatquittungen(klient: k, gruppe: "g")
        await m.laden()
        // Read 2 (refresh) and 3 (repeated by the failed save) are held back.
        k.chatLesesperre = 3
        let alte = Task { await m.laden() }
        await bis { k.chatLesungen == 2 }
        k.schreibFehler = true
        let erste = Task { await m.setzen(true) }
        await bis { k.chatLesungen == 3 }
        XCTAssertNotNil(m.fehler)
        k.schreibFehler = false
        await m.setzen(true)
        XCTAssertNil(m.fehler)
        k.chatLesesperre = 0
        await erste.value
        await alte.value
        XCTAssertNil(m.fehler, "error of the earlier save")
        XCTAssertEqual(m.einstellung?.eigeneWahl, true)

        // Without a later save the error survives the repeated refresh.
        let naechste = k.chatLesungen + 1
        k.chatLesesperre = naechste
        let lesen = Task { await m.laden() }
        await bis { k.chatLesungen == naechste }
        k.schreibFehler = true
        await m.setzen(false)
        k.chatLesesperre = 0
        await lesen.value
        XCTAssertNotNil(m.fehler)
        XCTAssertEqual(m.einstellung?.eigeneWahl, true)
    }

    /// AE-23: the tap on „Neue Nachricht“ reloads the open chat, and only while unlocked.
    @MainActor func testMitteilungGetippt() async {
        let a = AppModell(konfiguration: .init(server: "http://127.0.0.1:9", onion: nil,
                                               verzeichnis: FileManager.default.temporaryDirectory))
        let k = FalscherKlient()
        a.klient = k
        a.sicht.chatOffen(gruppe: "offen", titel: "anna", istGruppe: false)
        await a.mitteilungGetippt()
        XCTAssertEqual(k.neuGeladen, [], "locked: nothing")
        a.phase = .offen
        await a.mitteilungGetippt()
        XCTAssertEqual(k.neuGeladen, ["offen"])
        XCTAssertEqual(a.getipptGeladen, "offen")
        XCTAssertEqual(k.abrufe, 1, "open chat: the others are fetched too")
        // FE-10: the chat list shows the fetch after a tap (background) and after unlocking (closed app).
        a.sicht.chatZu(gruppe: "offen")
        XCTAssertFalse(a.wirdAbgerufen)
        k.abrufsperre = true
        let tippen = Task { await a.mitteilungGetippt() }
        await bis { a.wirdAbgerufen }
        k.abrufsperre = false
        await tippen.value
        XCTAssertFalse(a.wirdAbgerufen)
        k.abrufsperre = true
        await a.entsperrt()
        await bis { a.wirdAbgerufen }
        k.abrufsperre = false
        await bis { !a.wirdAbgerufen }
        XCTAssertEqual(k.abrufe, 3)
    }

    private static func chat(_ titel: String, _ text: String, _ zeit: UInt64, ungelesen: UInt32 = 0) -> Chatzeile {
        Chatzeile(gruppe: titel, titel: titel, art: .kontakt, letzte: nachricht(text: text, status: nil),
                  ungelesen: ungelesen, aktivitaetMs: zeit, pausiert: false, beendet: false, gestoert: false,
                  ohneBildschirmschutz: [])
    }

    @MainActor private func appMit(_ k: FalscherKlient) -> AppModell {
        let ordner = FileManager.default.temporaryDirectory.appendingPathComponent("signale-\(UUID().uuidString)")
        addTeardownBlock { try? FileManager.default.removeItem(at: ordner) }
        let a = AppModell(konfiguration: .init(server: "http://127.0.0.1:9", onion: nil, verzeichnis: ordner))
        a.klient = k
        return a
    }

    /// FE-13: the time limit reaches the core and its answer the app; the note of a waiting message is
    /// readable without a core.
    @MainActor func testAusgangImHintergrund() async throws {
        let ordner = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: ordner, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: ordner) }
        let a = AppModell(konfiguration: .init(server: "http://127.0.0.1:9", onion: nil, verzeichnis: ordner))
        let ohneKern = await a.hintergrund(hoechstens: 25)
        XCTAssertEqual(ohneKern, .fertig)
        let k = FalscherKlient()
        k.ausgangsende = .spaeter
        a.klient = k
        let ende = await a.hintergrund(hoechstens: 25)
        XCTAssertEqual(ende, .spaeter)
        let nochmal = await a.ausgangNachholen(hoechstens: 20)
        XCTAssertEqual(nochmal, .spaeter)
        XCTAssertEqual(k.grenzen, [25, 20])
        XCTAssertFalse(a.nachrichtWartet)
        try Data().write(to: ordner.appendingPathComponent("ausgang-offen"))
        XCTAssertTrue(a.nachrichtWartet)
    }

    /// BA-37: stored chats stand there while the fetch still runs; the new text comes only after it,
    /// also after a failed one.
    @MainActor func testChatlisteBeimOeffnen() async throws {
        let alt = [Self.chat("anna", "alt", 2), Self.chat("ben", "alt", 1)]
        for fehler in [false, true] {
            let k = FalscherKlient()
            k.stummgeschaltet = ["ben"]
            k.neueChats = [alt[0], Self.chat("ben", "neu", 3, ungelesen: 1)]
            k.abrufFehler = fehler
            let a = appMit(k)
            for getippt in [false, true] {
                k.chatzeilen = alt
                await a.chatliste?.laden()
                k.abrufsperre = true
                let tippen = getippt ? Task { await a.mitteilungGetippt() } : nil
                if !getippt { await a.entsperrt() }
                await bis { a.wirdAbgerufen }
                let l = try XCTUnwrap(a.chatliste)
                XCTAssertEqual(l.anzeige(abruf: a.wirdAbgerufen), .zeilen)
                XCTAssertEqual(l.chats.map(\.titel), ["anna", "ben"])
                XCTAssertEqual(l.stumm, ["ben"])
                k.abrufsperre = false
                await bis { !a.wirdAbgerufen }
                await tippen?.value
                XCTAssertEqual(l.chats.map(\.titel), fehler ? ["anna", "ben"] : ["ben", "anna"])
                XCTAssertEqual(l.chats.first { $0.titel == "ben" }?.letzte?.text, fehler ? "alt" : "neu")
                XCTAssertNil(l.fehler)
            }
        }
    }

    /// BA-37: nothing stored: skeleton until the fetch is done, then the chats or the empty card.
    @MainActor func testChatlisteOhneChats() async throws {
        for neu in [[], [Self.chat("anna", "neu", 1)]] {
            let k = FalscherKlient()
            k.neueChats = neu
            let a = appMit(k)
            let l = try XCTUnwrap(a.chatliste)
            XCTAssertEqual(l.anzeige(abruf: false), .geruest, "nothing read yet")
            k.abrufsperre = true
            await a.entsperrt()
            XCTAssertTrue(l.geladen)
            XCTAssertTrue(a.wirdAbgerufen)
            XCTAssertEqual(l.anzeige(abruf: a.wirdAbgerufen), .geruest)
            k.abrufsperre = false
            await bis { !a.wirdAbgerufen }
            XCTAssertEqual(l.anzeige(abruf: a.wirdAbgerufen), neu.isEmpty ? .leer : .zeilen)
        }
    }

    /// BA-37: locking discards titles and previews, also when a fetch still running reads them again.
    @MainActor func testChatlisteNachSperre() async throws {
        let k = FalscherKlient()
        k.chatzeilen = [Self.chat("anna", "geheim", 1)]
        let a = appMit(k)
        k.abrufsperre = true
        await a.entsperrt()
        XCTAssertEqual(a.chatliste?.chats.count, 1)
        a.meldenGesperrt()
        XCTAssertEqual(a.phase, .gesperrt)
        XCTAssertEqual(a.chatliste?.chats.count, 0)
        k.abrufsperre = false
        await bis { !a.wirdAbgerufen }
        XCTAssertEqual(a.chatliste?.chats.count, 0)
        XCTAssertEqual(a.chatliste?.geladen, false)
    }

    /// BA-37: a lock or reset during the first read of an unlock wins: no fetch, the app stays closed.
    @MainActor func testSperreBeimErstenLesen() async throws {
        for vorher in [AppModell.Phase.gesperrt, .registrieren] {
            for reset in [false, true] {
                let k = FalscherKlient()
                k.chatzeilen = [Self.chat("anna", "geheim", 1)]
                let a = appMit(k)
                a.zu(vorher)
                k.listensperre = true
                let oeffnen = Task { await a.entsperrt() }
                await bis { k.listenlesungen == 1 }
                let stand = a.sperrStand
                if reset { a.zurueckgesetzt(hinweis: "weg") } else { a.meldenGesperrt() }
                k.listensperre = false
                await oeffnen.value
                XCTAssertEqual(a.phase, reset ? .willkommen : .gesperrt)
                if !reset { XCTAssertEqual(a.sperrStand, stand + 1, "fresh lock screen") }
                XCTAssertEqual(k.abrufe, 0, "no fetch")
                XCTAssertFalse(a.wirdAbgerufen)
                XCTAssertEqual(a.chatliste?.chats.count, 0)
                // The next unlock works.
                if !reset {
                    await a.entsperrt()
                    XCTAssertEqual(a.phase, .offen)
                    await bis { k.abrufe == 1 && !a.wirdAbgerufen }
                }
            }
        }
    }

    /// BA-37: locked between „Tor is up“ and the start of the unlock that waited for it.
    @MainActor func testSperreNachTor() async throws {
        for gesperrt in [true, false] {
            let k = FalscherKlient()
            let a = appMit(k)
            a.zu(.gesperrt)
            a.meldenTor(TorStatus(phase: .startet, prozent: 30, text: "…", art: nil, details: ""))
            await a.geoeffnet()
            a.meldenTor(TorStatus(phase: .bereit, prozent: 100, text: "…", art: nil, details: ""))
            if gesperrt { a.meldenGesperrt() }
            if gesperrt { try await Task.sleep(nanoseconds: 50_000_000) } else { await bis { k.abrufe == 1 } }
            XCTAssertEqual(a.phase, gesperrt ? .gesperrt : .offen)
            XCTAssertEqual(k.abrufe, gesperrt ? 0 : 1)
        }
    }

    @MainActor private func bis(_ bedingung: () -> Bool) async {
        for _ in 0..<1000 where !bedingung() { await Task.yield(); try? await Task.sleep(nanoseconds: 2_000_000) }
        XCTAssertTrue(bedingung())
    }
}
