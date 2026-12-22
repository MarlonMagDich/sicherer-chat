import Foundation
import Klient
import XCTest
@testable import ChatLogik

/// End-to-end run of the app models against a local server and the scripted partner
/// `gegenstelle` (build/testumgebung.sh; run by build/ios_pruefen.sh). Skipped without
/// CHAT_SERVER / CHAT_EINLADUNG / CHAT_KONTAKTCODE.
final class EndeZuEndeTests: XCTestCase {
    private var ordner: URL!

    override func setUp() async throws {
        ordner = FileManager.default.temporaryDirectory.appendingPathComponent("chat-e2e-\(UUID().uuidString)")
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: ordner)
    }

    /// Polls `bedingung` (fetching first) for up to `sekunden`.
    @MainActor private func warten(_ sekunden: Double = 60, _ chat: ChatModell,
                                   _ bedingung: () -> Bool) async throws {
        let ende = Date().addingTimeInterval(sekunden)
        while Date() < ende {
            await chat.abholen()
            if bedingung() { return }
            try await Task.sleep(nanoseconds: 500_000_000)
        }
        XCTFail("Zeit abgelaufen; Nachrichten: \(chat.nachrichten.map(\.text))")
    }

    @MainActor func testRegistrierenKontaktNachrichtEinmalMeldenEntsperren() async throws {
        let u = ProcessInfo.processInfo.environment
        guard let server = u["CHAT_SERVER"], let einladung = u["CHAT_EINLADUNG"], let code = u["CHAT_KONTAKTCODE"] else {
            throw XCTSkip("keine Testumgebung (build/testumgebung.sh)")
        }
        let app = AppModell(konfiguration: .init(server: server, onion: nil, verzeichnis: ordner))
        app.starten()
        XCTAssertEqual(app.phase, .willkommen)
        let k = try XCTUnwrap(app.klient)

        // Registration with recall check.
        let r = Registrierung(klient: k, einladung: einladung)
        r.name = "app\(Int.random(in: 1000...9999))"
        r.verstanden = true
        r.zurAbfrage()
        for f in try XCTUnwrap(r.abfrage).fragen { r.antworten[f.id] = f.antwort }
        let ok = await r.pruefenUndErstellen()
        XCTAssertTrue(ok, r.fehler ?? "")
        await app.entsperrt()
        XCTAssertEqual(app.phase, .einfuehrung)
        await app.einfuehrungFertig()
        XCTAssertEqual(app.phase, .offen)

        // Contact by code.
        let h = KontaktHinzufuegen(klient: k)
        let eingeloest = await h.codeEinloesen(code)
        XCTAssertTrue(eingeloest, h.fehler ?? "")
        XCTAssertEqual(h.meldung, "gegenstelle ist jetzt dein Kontakt.")
        let liste = Chatliste(klient: k)
        await liste.laden()
        let zeile = try XCTUnwrap(liste.chats.first)
        XCTAssertEqual(zeile.titel, "gegenstelle")

        // Text message and reply; the partner's one-time message arrives as placeholder.
        let chat = ChatModell(klient: k, gruppe: zeile.gruppe)
        await chat.laden()
        chat.entwurf = "Hallo"
        await chat.senden()
        XCTAssertNil(chat.fehler)
        try await warten(60, chat) {
            chat.nachrichten.contains { $0.text == "Antwort: Hallo" }
                && chat.nachrichten.contains { $0.einmal && !$0.eigen }
        }
        let einmal = try XCTUnwrap(chat.nachrichten.first { $0.einmal && !$0.eigen })
        XCTAssertEqual(ChatModell.einmalText(einmal), "Einmal-Nachricht – antippen zum Öffnen")
        XCTAssertEqual(einmal.text, "", "Inhalt erst nach dem Öffnen")
        await chat.einmalOeffnen(einmal)
        XCTAssertEqual(chat.offen?.inhalt.text, "Geheim von der Gegenstelle")
        await chat.einmalSchliessen()
        XCTAssertNil(chat.offen)
        let danach = try XCTUnwrap(chat.nachrichten.first { $0.id == einmal.id })
        XCTAssertTrue(danach.geoeffnet)
        XCTAssertFalse(ChatModell.einmalOeffenbar(danach))

        // Own one-time message: the partner opens it once.
        chat.einmal = true
        chat.entwurf = "Nur einmal"
        await chat.senden()
        XCTAssertFalse(chat.einmal)
        try await warten(60, chat) { chat.nachrichten.contains { $0.text == "Einmal gelesen" } }
        let eigene = try XCTUnwrap(chat.nachrichten.first { $0.einmal && $0.eigen })
        XCTAssertNotEqual(eigene.text, "Nur einmal", "der Absender behält keine Kopie")

        // Ticks (AE-23): the partner reads everything it gets, so „Hallo“ is read.
        try await warten(60, chat) {
            chat.nachrichten.first { $0.text == "Hallo" }.flatMap { Sendeanzeige($0) } == .gelesen
        }
        // Switched off for this chat: sent, answered, but no read tick on this side.
        let q = Chatquittungen(klient: k, gruppe: zeile.gruppe)
        await q.laden()
        XCTAssertEqual(q.einstellung, Quittungseinstellung(an: true, eigeneWahl: nil, partnerAus: false))
        await q.setzen(false)
        XCTAssertNil(q.fehler)
        await q.laden()
        XCTAssertEqual(q.einstellung, Quittungseinstellung(an: false, eigeneWahl: false, partnerAus: false))
        chat.entwurf = "Ohne Haken"
        await chat.senden()
        try await warten(60, chat) { chat.nachrichten.contains { $0.text == "Antwort: Ohne Haken" } }
        let ohne = try XCTUnwrap(chat.nachrichten.first { $0.text == "Ohne Haken" })
        XCTAssertEqual(Sendeanzeige(ohne), .gesendet)
        await q.setzen(nil)
        // The global switch reaches every chat without its own choice.
        let global = SicherheitsEinstellungen(klient: k)
        await global.laden()
        XCTAssertEqual(global.quittungen, true)
        await global.quittungenSetzen(false)
        XCTAssertEqual(global.quittungen, false)
        await q.laden()
        XCTAssertFalse(q.standard)
        XCTAssertEqual(q.einstellung?.an, false)
        await global.quittungenSetzen(true)

        // Device level of a contact without confirmation from the pinned key.
        let kontakte = KontakteModell(klient: k)
        await kontakte.laden()
        let stufe = await kontakte.stufe("gegenstelle")
        XCTAssertEqual(stufe, .warnung)

        // Report one received message (without blocking).
        let m = MeldenModell(klient: k, gruppe: zeile.gruppe)
        await m.laden()
        XCTAssertTrue(m.istKontakt)
        m.umschalten(try XCTUnwrap(m.empfangen.first).id)
        m.auchBlockieren = false
        let danke = await m.senden()
        XCTAssertEqual(danke, "Danke für deine Meldung.", m.fehler ?? "")

        // Lock and unlock with the passphrase.
        await app.sperren()
        XCTAssertEqual(app.phase, .gesperrt)
        let e = Entsperren(klient: k)
        e.passphrase = "falsch falsch falsch"
        let falsch = await e.versuchen(.passphrase)
        XCTAssertFalse(falsch)
        XCTAssertNotNil(e.fehler)
        XCTAssertFalse(e.geoeffnet, "FE-02: a failed attempt keeps the controls and shows the error")
        e.passphrase = r.vorschlag.text
        let offen = await e.versuchen(.passphrase)
        XCTAssertTrue(offen, e.fehler ?? "")
        // FE-02: after a successful unlock the screen stays on „Chats werden geöffnet …“ and no
        // second attempt (e.g. a second Face ID prompt) can start.
        XCTAssertTrue(e.geoeffnet)
        XCTAssertFalse(e.laeuft)
        let nochmal = await e.versuchen(.geraet)
        XCTAssertFalse(nochmal)
        XCTAssertNil(e.fehler)

        // AE-23: unlocked while Tor still starts → wait on the lock screen, then open by itself.
        XCTAssertTrue(app.selbstGesperrt, "no Face ID prompt right after „Jetzt sperren“")
        app.meldenTor(TorStatus(phase: .startet, prozent: 30, text: "…", art: nil, details: ""))
        await app.geoeffnet()
        XCTAssertTrue(app.wartetAufTor)
        XCTAssertEqual(app.phase, .gesperrt)
        app.meldenTor(TorStatus(phase: .bereit, prozent: 100, text: "Verbunden über Tor.", art: nil, details: ""))
        XCTAssertFalse(app.wartetAufTor)
        for _ in 0..<100 where app.phase != .offen { try await Task.sleep(nanoseconds: 50_000_000) }
        XCTAssertEqual(app.phase, .offen)

        // Locked while waiting: a fresh lock screen, and Tor alone does not open it.
        await app.sperren()
        let stand = app.sperrStand
        app.meldenTor(TorStatus(phase: .startet, prozent: 30, text: "…", art: nil, details: ""))
        await app.geoeffnet()
        await app.sperren()
        XCTAssertFalse(app.wartetAufTor)
        XCTAssertEqual(app.sperrStand, stand + 1)
        app.meldenTor(TorStatus(phase: .bereit, prozent: 100, text: "Verbunden über Tor.", art: nil, details: ""))
        try await Task.sleep(nanoseconds: 200_000_000)
        XCTAssertEqual(app.phase, .gesperrt)
    }
}
