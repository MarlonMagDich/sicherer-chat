import Foundation
import Klient
import XCTest
@testable import ChatLogik

/// Deterministic generator for the question order.
struct Folge: RandomNumberGenerator {
    var zustand: UInt64
    mutating func next() -> UInt64 {
        zustand = zustand &* 6364136223846793005 &+ 1442695040888963407
        return zustand
    }
}

final class AbfrageTests: XCTestCase {
    func testZweiWoerterUndZahl() {
        let v = passphraseErzeugen()
        XCTAssertEqual(v.woerter.count, 12)
        for start in UInt64(1)...20 {
            var r = Folge(zustand: start)
            let a = Abfrage(v, zufall: &r)
            XCTAssertEqual(a.fragen.count, 3)
            XCTAssertEqual(a.fragen.filter { $0.text == "Welche Zahl ist enthalten?" }.count, 1)
            let woerter = a.fragen.filter { $0.id >= 0 }
            XCTAssertEqual(Set(woerter.map(\.id)).count, 2)
            for f in woerter {
                XCTAssertTrue(f.text.hasPrefix("Was ist das "), f.text)
                XCTAssertTrue(f.text.hasSuffix(" Wort?"))
                XCTAssertEqual(f.antwort, v.woerter[f.id])
            }
        }
    }

    func testBestanden() {
        let v = passphraseErzeugen()
        let a = Abfrage(v)
        var antworten: [Int: String] = [:]
        for f in a.fragen { antworten[f.id] = "  \(f.antwort.uppercased()) " }
        XCTAssertTrue(a.bestanden(antworten))
        let erste = a.fragen[0].id
        antworten[erste] = "falsch"
        XCTAssertFalse(a.bestanden(antworten))
        XCTAssertFalse(a.bestanden([:]))
    }

    func testOrdnungszahlen() {
        XCTAssertEqual(Abfrage.ordnungszahlen.count, 12)
        XCTAssertEqual(Abfrage.ordnungszahlen[4], "fünfte")
    }
}

final class RegistrierungTests: XCTestCase {
    private var ordner: URL!

    override func setUp() async throws {
        ordner = FileManager.default.temporaryDirectory.appendingPathComponent("chat-test-\(UUID().uuidString)")
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: ordner)
    }

    @MainActor private func app() -> AppModell {
        AppModell(konfiguration: .init(server: "http://127.0.0.1:9", onion: nil, verzeichnis: ordner))
    }

    @MainActor func testNeuesGeraetZeigtWillkommen() async {
        let a = app()
        a.starten()
        XCTAssertEqual(a.phase, .willkommen)
        XCTAssertNotNil(a.klient)
    }

    /// AE-17: the biometric permission is asked before the device key is created; a refusal
    /// shows the text, a cancel shows nothing, and neither sets anything up.
    @MainActor func testFaceIdFreigabeVorDemEinrichten() async {
        let a = app()
        a.starten()
        let w = Entsperrwege(klient: a.klient!)
        await w.geraetEinrichten(freigabe: { "Face ID ist für mmd. chat nicht erlaubt." })
        XCTAssertEqual(w.fehler, "Face ID ist für mmd. chat nicht erlaubt.")
        XCTAssertFalse(w.laeuft)
        XCTAssertFalse(w.mitGeraet)
        await w.geraetEinrichten(freigabe: { "" })
        XCTAssertNil(w.fehler)
        XCTAssertNil(w.meldung)
    }

    /// D-34: the local test server runs without Tor (no bar); a bootstrapping Tor shows the bar.
    @MainActor func testTorLeisteNurWaehrendDesStarts() async {
        let a = app()
        a.starten()
        XCTAssertEqual(a.tor?.phase, .aus)
        XCTAssertFalse(a.torLaedt)
        XCTAssertTrue(a.torBereit, "local test server without Tor")
        a.meldenTor(TorStatus(phase: .startet, prozent: 30, text: "…", art: nil, details: ""))
        XCTAssertTrue(a.torLaedt)
        XCTAssertFalse(a.torBereit, "the app opens only once Tor is connected")
        a.meldenTor(TorStatus(phase: .fehler, prozent: 30, text: "…", art: .zeitlimit, details: ""))
        XCTAssertFalse(a.torBereit)
        a.meldenTor(TorStatus(phase: .bereit, prozent: 100, text: "Verbunden über Tor.", art: nil, details: ""))
        XCTAssertFalse(a.torLaedt)
    }

    /// D-34/T09: „Verbindungsprobleme“ after a failure, closable, back on the next failure and
    /// gone once Tor is ready; status details in German.
    @MainActor func testVerbindungsprobleme() async {
        let a = app()
        a.starten()
        XCTAssertFalse(a.torProblemZeigen)
        let fehler = TorStatus(phase: .fehler, prozent: 40, text: "Die Verbindung über Tor hat zu lange gedauert.",
                               art: .zeitlimit, details: "")
        a.meldenTor(fehler)
        XCTAssertTrue(a.torProblemZeigen)
        a.torProblemSchliessen()
        XCTAssertFalse(a.torProblemZeigen)
        a.meldenTor(fehler)
        XCTAssertFalse(a.torProblemZeigen, "same failure stays closed")
        a.meldenTor(TorStatus(phase: .startet, prozent: 41, text: "…", art: nil, details: ""))
        a.meldenTor(fehler)
        XCTAssertTrue(a.torProblemZeigen, "new failure shows it again")
        a.meldenTor(TorStatus(phase: .bereit, prozent: 100, text: "Verbunden über Tor.", art: nil, details: ""))
        XCTAssertFalse(a.torProblemZeigen)
        XCTAssertEqual(TorAnzeige.details(TorStatus(phase: .fehler, prozent: 40, text: "x", art: .blockiert, details: "clock skew")),
                       ["Status: x", "Fortschritt: 40 %", "Ursache: Tor-Netzwerk nicht erreichbar", "Meldung: clock skew"])
        let t = torTexte()
        XCTAssertEqual(t.fehlerTitel, "Verbindungsprobleme")
        XCTAssertEqual(t.erneutVersuchen, "Erneut versuchen")
        XCTAssertEqual(t.hilfe.count, 5)
    }

    /// Every load ends the skeleton, also when the server is unreachable.
    @MainActor func testLadenEndetImmer() async {
        let a = app()
        a.starten()
        let k = a.klient!
        let chats = Chatliste(klient: k)
        XCTAssertFalse(chats.geladen)
        await chats.laden()
        XCTAssertTrue(chats.geladen)
        let kontakte = KontakteModell(klient: k)
        await kontakte.laden()
        XCTAssertTrue(kontakte.geladen)
        let chat = ChatModell(klient: k, gruppe: "unbekannt")
        XCTAssertFalse(chat.geladen)
        await chat.abholen()
        XCTAssertTrue(chat.geladen)
        let einstellungen = SicherheitsEinstellungen(klient: k)
        await einstellungen.laden()
        XCTAssertTrue(einstellungen.geladen)
    }

    @MainActor func testFormularRegeln() async throws {
        let a = app()
        a.starten()
        let r = Registrierung(klient: try XCTUnwrap(a.klient), einladung: "https://chat.marlonmagdich.de/#einladung=abcd-efgh")
        XCTAssertEqual(r.einladungNormal, "abcd-efgh")
        XCTAssertEqual(r.vorschlag.woerter.count, 12)
        r.name = "Ab"
        XCTAssertEqual(r.namePruefung, .ungueltig)
        XCTAssertEqual(r.nameInfo.text, "3–32 Zeichen: Kleinbuchstaben, Ziffern, Punkt und Unterstrich.")
        r.name = "marlon_1"
        XCTAssertEqual(r.namePruefung, .pruefen)
        XCTAssertFalse(r.weiterMoeglich, "ohne Häkchen")
        r.verstanden = true
        XCTAssertTrue(r.weiterMoeglich)
        let alt = r.vorschlag
        r.neuerVorschlag()
        XCTAssertNotEqual(r.vorschlag, alt)
        XCTAssertFalse(r.verstanden)
    }

    @MainActor func testFalscheAntwortZurueckZumFormular() async throws {
        let a = app()
        a.starten()
        let r = Registrierung(klient: try XCTUnwrap(a.klient), einladung: "code")
        r.name = "marlon"
        r.verstanden = true
        r.zurAbfrage()
        XCTAssertEqual(r.schritt, .abfrage)
        for f in try XCTUnwrap(r.abfrage).fragen { r.antworten[f.id] = "falsch" }
        let ok = await r.pruefenUndErstellen()
        XCTAssertFalse(ok)
        XCTAssertEqual(r.schritt, .formular)
        XCTAssertEqual(r.fehler, "Mindestens eine Antwort stimmt nicht. Schau dir deine Passphrase noch einmal an und speichere sie sicher.")
    }

    @MainActor func testServerNichtErreichbarGibtDeutschenFehler() async throws {
        let a = app()
        a.starten()
        let r = Registrierung(klient: try XCTUnwrap(a.klient), einladung: "code")
        r.name = "marlon"
        r.verstanden = true
        r.zurAbfrage()
        for f in try XCTUnwrap(r.abfrage).fragen { r.antworten[f.id] = f.antwort }
        let ok = await r.pruefenUndErstellen()
        XCTAssertFalse(ok)
        let f = try XCTUnwrap(r.fehler)
        XCTAssertFalse(f.isEmpty)
        XCTAssertNil(f.range(of: "error", options: .caseInsensitive), f)
    }
}
