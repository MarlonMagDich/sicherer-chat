import XCTest
@testable import ChatLogik

/// Invite links opened with the app (FE-15); same cases as Android.
final class EinladungslinksTests: XCTestCase {
    private final class Speicher: Linkspeicher, @unchecked Sendable {
        var text: String?
        init(_ text: String? = nil) { self.text = text }
        func lesen() -> String? { text }
        func schreiben(_ text: String) { self.text = text }
        func loeschen() { text = nil }
    }

    private let seite = "https://chat.marlonmagdich.de"
    /// Expires at hour 499584 (2026-12-28).
    private let code = "003s-z000-0000-0000-0000-0000-0000-0000"
    private let ablauf = Date(timeIntervalSince1970: 499_584 * 3600)

    @MainActor func testGemerktUeberNeustart() async {
        let s = Speicher(), vorher = ablauf.addingTimeInterval(-1)
        let l = Einladungslinks(speicher: s) { vorher }
        l.annehmen("\(seite)/#einladung=\(code)")
        l.annehmen("\(seite)/einladung#kontakt=\(code)")
        XCTAssertNil(l.hinweis)
        let neu = Einladungslinks(speicher: s) { vorher }
        neu.laden()
        XCTAssertEqual(neu.konto?.code, code)
        XCTAssertEqual(neu.kontaktNehmen(), code)
        XCTAssertNil(neu.kontaktNehmen(), "handed over once")
        XCTAssertNotNil(s.text)
        neu.kontoVergessen()
        XCTAssertNil(s.text)
    }

    /// The app stays open past the expiry: storage and prefilled field are cleared, a typed code stays.
    @MainActor func testAblaufBeiOffenerApp() async throws {
        let ordner = FileManager.default.temporaryDirectory.appendingPathComponent("links-\(UUID().uuidString)")
        addTeardownBlock { try? FileManager.default.removeItem(at: ordner) }
        let s = Speicher()
        var jetzt = ablauf.addingTimeInterval(-1)
        let l = Einladungslinks(speicher: s) { jetzt }
        l.annehmen("\(seite)/einladung#einladung=\(code)")
        let a = AppModell(konfiguration: .init(server: "http://127.0.0.1:9", onion: nil, verzeichnis: ordner))
        a.starten()
        let k = try XCTUnwrap(a.klient)
        let r = Registrierung(klient: k, einladung: try XCTUnwrap(l.konto).code)
        let getippt = Registrierung(klient: k, einladung: code)
        getippt.einladung = "abcd"
        l.pruefen()
        XCTAssertEqual(l.konto?.code, code)
        XCTAssertNil(l.hinweis)
        r.schritt = .abfrage
        jetzt = ablauf
        l.pruefen()
        XCTAssertNil(l.konto)
        XCTAssertNil(s.text)
        XCTAssertTrue(l.hinweis!.contains("abgelaufen"))
        r.linkUebernehmen(l.konto?.code)
        getippt.linkUebernehmen(l.konto?.code)
        XCTAssertEqual(r.einladung, "")
        XCTAssertEqual(r.schritt, .formular)
        XCTAssertEqual(getippt.einladung, "abcd")
    }

    /// Expired between two checks of the timer: „Weiter“ and „Prüfen und Konto erstellen“ check themselves.
    @MainActor func testAblaufBeimWeitergehen() async throws {
        let ordner = FileManager.default.temporaryDirectory.appendingPathComponent("links-\(UUID().uuidString)")
        addTeardownBlock { try? FileManager.default.removeItem(at: ordner) }
        let a = AppModell(konfiguration: .init(server: "http://127.0.0.1:9", onion: nil, verzeichnis: ordner))
        a.starten()
        let k = try XCTUnwrap(a.klient)
        for erstBeimErstellen in [false, true] {
            let s = Speicher()
            var jetzt = ablauf.addingTimeInterval(-1)
            let l = Einladungslinks(speicher: s) { jetzt }
            l.annehmen("\(seite)/einladung#einladung=\(code)")
            let r = Registrierung(klient: k, einladung: try XCTUnwrap(l.konto).code, linkAktuell: {
                l.pruefen()
                return l.konto?.code
            })
            r.schritt = .formular
            r.name = "anna"
            r.verstanden = true
            XCTAssertTrue(r.weiterMoeglich)
            if erstBeimErstellen {
                r.zurAbfrage()
                XCTAssertEqual(r.schritt, .abfrage)
                for f in try XCTUnwrap(r.abfrage).fragen { r.antworten[f.id] = f.antwort }
                jetzt = ablauf
                let erstellt = await r.pruefenUndErstellen()
                XCTAssertFalse(erstellt)
                XCTAssertNil(r.fehler, "no request sent")
            } else {
                jetzt = ablauf
                r.zurAbfrage()
                XCTAssertNil(r.abfrage)
            }
            XCTAssertEqual(r.schritt, .formular)
            XCTAssertEqual(r.einladung, "")
            XCTAssertNil(s.text)
            XCTAssertTrue(l.hinweis!.contains("abgelaufen"))
        }
    }

    @MainActor func testAbgelaufenUndUnvollstaendig() async {
        let s = Speicher("\(seite)/einladung#kontakt=\(code)"), jetzt = ablauf
        let l = Einladungslinks(speicher: s) { jetzt }
        l.laden()
        XCTAssertNil(l.kontakt)
        XCTAssertNil(s.text, "expired: deleted")
        l.annehmen("\(seite)/einladung#kontakt=\(code)")
        XCTAssertTrue(l.hinweis!.contains("abgelaufen"))
        l.annehmen("\(seite)/einladung#kontakt=abc")
        XCTAssertTrue(l.hinweis!.contains("unvollständig"))
        l.hinweis = nil
        l.annehmen("\(seite)/")
        XCTAssertNil(l.hinweis, "start page without a code only opens the app")
    }

    @MainActor func testLoeschenVerwirftLinks() async {
        let ordner = FileManager.default.temporaryDirectory.appendingPathComponent("links-\(UUID().uuidString)")
        addTeardownBlock { try? FileManager.default.removeItem(at: ordner) }
        let s = Speicher()
        let a = AppModell(konfiguration: .init(server: "http://127.0.0.1:9", onion: nil, verzeichnis: ordner, linkspeicher: s))
        a.linkErhalten("\(seite)/einladung#kontakt=zzzz-zzzz-zzzz-zzzz-zzzz-zzzz-zzzz-zzzz")
        XCTAssertEqual(a.phase, .willkommen)
        XCTAssertNotNil(a.links.kontakt)
        XCTAssertNotNil(s.text)
        a.zurueckgesetzt(hinweis: nil)
        XCTAssertNil(a.links.kontakt)
        XCTAssertNil(s.text)
    }
}
