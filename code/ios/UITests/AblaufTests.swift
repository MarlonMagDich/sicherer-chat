import XCTest

/// UI tests on the simulator (BA-22/T10) against build/testumgebung.sh: local server without
/// attestation/Tor and the scripted partner „gegenstelle“. The runner passes CHAT_SERVER,
/// CHAT_EINLADUNG, CHAT_KONTAKTCODE and optionally CHAT_BILDER (directory for screenshots)
/// via TEST_RUNNER_* variables.
final class AblaufTests: XCTestCase {
    private var app: XCUIApplication!
    private var umgebung: [String: String] { ProcessInfo.processInfo.environment }

    override func setUpWithError() throws {
        continueAfterFailure = false
        guard umgebung["CHAT_SERVER"] != nil else { throw XCTSkip("keine Testumgebung") }
        app = XCUIApplication()
        app.launchEnvironment["CHAT_SERVER"] = umgebung["CHAT_SERVER"]
        app.launchEnvironment["CHAT_ZURUECKSETZEN"] = "1"
    }

    /// On every failure: screenshot plus element tree next to the step screenshots, so CI shows
    /// what the app displayed (the .xcresult needs xcresulttool, which only exists on macOS).
    override func record(_ issue: XCTIssue) {
        if let app, let ordner = umgebung["CHAT_BILDER"] {
            let geraet = umgebung["SIMULATOR_DEVICE_NAME"] ?? "geraet"
            let basis = URL(fileURLWithPath: ordner).appendingPathComponent("\(geraet)-fehler")
            try? XCUIScreen.main.screenshot().pngRepresentation
                .write(to: basis.appendingPathExtension("png"))
            let text = "\(issue.compactDescription)\n\n\(app.debugDescription)"
            try? text.write(to: basis.appendingPathExtension("txt"), atomically: true, encoding: .utf8)
        }
        super.record(issue)
    }

    func testRegistrierungNachrichtUndEinmal() throws {
        app.launchEnvironment["CHAT_MITTEILUNG"] = "1"
        app.launch()
        // Permission for the local test notification (asked once per simulator); second button = allow.
        let erlaubnis = springboard.alerts.firstMatch
        if erlaubnis.waitForExistence(timeout: 10) { erlaubnis.buttons.element(boundBy: 1).tap() }
        registrieren()
        kontaktPerCode()
        nachricht()
        warnungLoeschenUndRegel()
        einmal()
        mitteilungAntippen()
        torOhneSchalter()
        benachrichtigungen()
    }

    /// AE-23: skeleton and sending bubble pulse, and stop and resume while visible when the system
    /// setting „Bewegung reduzieren“ changes.
    func testBewegungReduzieren() throws {
        addTeardownBlock { try? Self.bewegungReduzieren(false) }
        try Self.bewegungReduzieren(false)
        app.launchEnvironment["CHAT_PULS"] = "1"
        app.launch()
        try pulsPruefen(reduziert: false, "normal")
        // BA-37: a chat row is as high while its message line loads as with the text, and so is the skeleton.
        let hoehen = app.staticTexts["zeilenhoehen"].label.split(separator: " ").compactMap { Double($0) }
        XCTAssertEqual(hoehen.count, 3)
        XCTAssertGreaterThan(hoehen[2], 20)
        XCTAssertEqual(hoehen[1], hoehen[2], accuracy: 0.5, "row changes its height when the text comes")
        XCTAssertEqual(hoehen[0], hoehen[2], accuracy: 0.5, "skeleton row differs from a real one")
        try Self.bewegungReduzieren(true)
        try pulsPruefen(reduziert: true, "switched on while pulsing")
        try Self.bewegungReduzieren(false)
        try pulsPruefen(reduziert: false, "switched off again")
        app.terminate()
        try Self.bewegungReduzieren(true)
        app.launch()
        try pulsPruefen(reduziert: true, "on from the start")
    }

    /// BA-37: the production list while a fetch is held: skeleton or chats, never both, and no row moves;
    /// pull-to-refresh keeps the texts.
    func testChatlisteBeimAbruf() throws {
        app.launchEnvironment["CHAT_LISTE"] = "1"
        app.launch()
        let stand = app.staticTexts["probe-stand"]
        func warten(_ text: String) {
            let da = expectation(for: NSPredicate(format: "label == %@", text), evaluatedWith: stand)
            wait(for: [da], timeout: 15)
        }
        func anzahl(_ text: String) -> Int {
            app.cells.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", text)).count
        }
        func zeilen() -> [CGRect] { app.cells.allElementsBoundByIndex.map(\.frame).sorted { $0.minY < $1.minY } }
        /// The row of each chat, found by its title, in the order of the fixture.
        func chatzeilen(_ fall: String) -> [CGRect] {
            XCTAssertEqual(app.cells.count, 3, fall)
            return ["anna", "ben 🎉", "mia"].map { titel in
                let zelle = app.cells.containing(NSPredicate(format: "label CONTAINS %@", titel))
                XCTAssertEqual(zelle.count, 1, "\(titel): \(fall)")
                return zelle.firstMatch.frame
            }
        }
        /// Each chat in its own row as before, all moved by `versatz`.
        func gleich(_ a: [CGRect], _ b: [CGRect], versatz: CGFloat = 0, _ fall: String) {
            XCTAssertEqual(a.count, b.count, fall)
            for (x, y) in zip(a, b) {
                XCTAssertEqual(x.minY, y.minY + versatz, accuracy: 0.5, fall)
                XCTAssertEqual(x.height, y.height, accuracy: 0.5, fall)
            }
        }
        let ziehen = app.buttons["probe-ziehen"]
        func ziehenIst(_ anfang: String) {
            ziehen.tap()
            let da = expectation(for: NSPredicate(format: "label BEGINSWITH %@", anfang), evaluatedWith: ziehen)
            let ergebnis = XCTWaiter().wait(for: [da], timeout: 5)
            XCTAssertEqual(ergebnis, .completed, "refresh probe: expected „\(anfang)“, is „\(ziehen.label)“")
        }
        let geruest = app.descendants(matching: .any)["geruest"].firstMatch
        let laden = app.descendants(matching: .any)["chats-laden"].firstMatch
        let frei = app.buttons["probe-frei"]

        // Nothing stored, first fetch held: only the skeleton.
        warten("wartet 1")
        XCTAssertTrue(geruest.waitForExistence(timeout: 5))
        XCTAssertTrue(laden.exists, "FE-10 indicator during the full fetch")
        XCTAssertEqual(anzahl("anna"), 0)
        XCTAssertFalse(app.staticTexts["Noch keine Chats"].exists)
        let leer = zeilen()
        frei.tap()
        warten("ruht 1")
        XCTAssertTrue(laden.waitForNonExistence(timeout: 5))
        XCTAssertTrue(geruest.waitForNonExistence(timeout: 2), "no skeleton next to chats")
        XCTAssertGreaterThan(anzahl("Stand 1"), 0)
        let geladen = chatzeilen("loaded")
        XCTAssertLessThan(geladen[0].minY, geladen[1].minY)
        XCTAssertLessThan(geladen[1].minY, geladen[2].minY)
        gleich(Array(leer.prefix(1)), Array(geladen.prefix(1)), "first skeleton row and first chat")

        // Full fetch with stored chats: rows stay, only the message lines load.
        app.buttons["probe-voll"].tap()
        warten("wartet 2")
        XCTAssertTrue(laden.waitForExistence(timeout: 5), "FE-10 indicator")
        XCTAssertFalse(geruest.exists, "no skeleton next to chats")
        XCTAssertGreaterThan(anzahl("anna"), 0)
        XCTAssertGreaterThan(anzahl("Nachricht wird geladen"), 0)
        XCTAssertEqual(anzahl("Stand"), 0)
        gleich(chatzeilen("previews loading"), geladen, "previews loading")
        frei.tap()
        warten("ruht 2")
        XCTAssertTrue(laden.waitForNonExistence(timeout: 5))
        XCTAssertGreaterThan(anzahl("Stand 2"), 0)
        gleich(chatzeilen("texts back"), geladen, "texts back")

        // Pull-to-refresh: the texts stay, the system indicator spins above the rows until the fetch ends.
        ziehenIst("aus")
        let oben = app.cells.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        oben.press(forDuration: 0.1, thenDragTo: oben.withOffset(CGVector(dx: 0, dy: 350)))
        warten("wartet 3")
        Thread.sleep(forTimeInterval: 1)
        XCTAssertGreaterThan(anzahl("Stand 2"), 0, "texts stay visible")
        XCTAssertEqual(anzahl("Nachricht wird geladen"), 0)
        XCTAssertFalse(geruest.exists)
        XCTAssertFalse(laden.exists, "one indicator only")
        let gezogen = chatzeilen("refreshing")
        XCTAssertGreaterThan(gezogen[0].minY, geladen[0].minY + 20, "refresh indicator above the rows")
        gleich(gezogen, geladen, versatz: gezogen[0].minY - geladen[0].minY, "refreshing")
        // The control says it refreshes and is on screen, and its spinner is really drawn: pixels change there.
        ziehenIst("aktiv ")
        let sonde = ziehen.label
        let r = sonde.split(separator: " ").compactMap { Double($0) }
        guard r.count == 4 else { return XCTFail("refresh probe without a frame: „\(sonde)“") }
        let rahmen = CGRect(x: r[0], y: r[1], width: r[2], height: min(r[3], gezogen[0].minY - r[1]))
        var bilder: [XCUIScreenshot] = []
        for _ in 0..<8 {
            bilder.append(XCUIScreen.main.screenshot())
            Thread.sleep(forTimeInterval: 0.13)
        }
        XCTAssertGreaterThan(try schwankung(bilder, rahmen), 8, "refresh indicator spins")
        warten("wartet 3")
        frei.tap()
        warten("ruht 3")
        Thread.sleep(forTimeInterval: 1.5)
        XCTAssertGreaterThan(anzahl("Stand 3"), 0)
        gleich(chatzeilen("after the refresh"), geladen, "after the refresh")
        ziehenIst("aus")
    }

    /// BA-41: the production group chat over a fake core: typing bubble, scrolling, group lines and
    /// every member state in the list and at the sender name.
    func testGruppenchat() throws {
        app.launchEnvironment["CHAT_CHAT"] = "1"
        app.launch()
        let letzte = app.staticTexts["Hallo zusammen"]
        XCTAssertTrue(letzte.waitForExistence(timeout: 20))
        ganzZuSehen("Hallo zusammen", "opening shows the end")
        XCTAssertTrue(app.staticTexts["ben hat kim, mia und noch-ein-langer-benutzername hinzugefügt"].exists)

        // At the end: the bubble comes into view, the message takes its place.
        let blase = app.descendants(matching: .any)["tippblase"].firstMatch
        app.buttons["probe-tippen"].tap()
        XCTAssertTrue(blase.waitForExistence(timeout: 5))
        XCTAssertEqual(blase.label, "jonas und mia tippen…")
        Thread.sleep(forTimeInterval: 1)
        ganzZuSehen("tippblase", "typing bubble")
        XCTAssertTrue(letzte.isHittable)
        bild("30-gruppenchat")
        // Stopping removes the bubble without a message.
        app.buttons["probe-tippen"].tap()
        XCTAssertTrue(blase.waitForNonExistence(timeout: 5))
        XCTAssertTrue(letzte.isHittable)

        // The message arrives while the bubble is visible and takes its place: the history only moves
        // up by the difference, never down and back.
        app.buttons["probe-tippen"].tap()
        XCTAssertTrue(blase.waitForExistence(timeout: 5))
        ganzZuSehen("tippblase", "bubble before the message")
        Thread.sleep(forTimeInterval: 1)
        var orte = [letzte.frame.minY]
        let unten = blase.frame.maxY
        app.buttons["probe-neu"].tap()
        for _ in 0..<5 { orte.append(letzte.frame.minY) }
        let neue = app.staticTexts.matching(NSPredicate(format: "label == 'Da ist sie'")).firstMatch
        XCTAssertTrue(neue.waitForExistence(timeout: 5))
        XCTAssertFalse(blase.exists, "message instead of the bubble")
        Thread.sleep(forTimeInterval: 1)
        orte.append(letzte.frame.minY)
        for (a, b) in zip(orte, orte.dropFirst()) { XCTAssertLessThanOrEqual(b, a + 1, "no jump: \(orte)") }
        ganzZuSehen("Da ist sie", "new message")
        XCTAssertLessThanOrEqual(neue.frame.maxY, unten + 1, "ends where the bubble ended")

        // Every member state at the sender name; nothing at blocked and ambiguous ones.
        let aktion = app.buttons["mitglied-aktion"]
        let staende = [("neu", "Als Kontakt hinzufügen"), ("offen", "Angefragt"), ("fragt", "Anfrage annehmen"), ("kontakt", "Chat öffnen")]
        func absender(_ name: String) -> XCUIElement {
            app.buttons.matching(NSPredicate(format: "identifier == 'absender' AND label BEGINSWITH %@", name)).firstMatch
        }
        func schliessen() {
            app.buttons["Schließen"].tap()
            XCTAssertTrue(aktion.waitForNonExistence(timeout: 5))
        }
        for name in ["blockiert", "doppelt"] {
            XCTAssertTrue(app.staticTexts[name].firstMatch.exists, name)
            XCTAssertFalse(absender(name).exists, name)
        }
        for (name, text) in staende {
            // Of several messages of one sender the last one: it is near the end.
            let alle = app.buttons.matching(NSPredicate(format: "identifier == 'absender' AND label BEGINSWITH %@", name))
            tippen(alle.element(boundBy: alle.count - 1))
            XCTAssertTrue(aktion.waitForExistence(timeout: 5), name)
            XCTAssertEqual(aktion.label, text, name)
            if name == "neu" { bild("31-mitglied") }
            schliessen()
        }

        // The same in the member list, where the whole row offers the action.
        app.buttons["Gruppeninfo"].tap()
        for (name, text) in staende {
            tippen(app.staticTexts[name].firstMatch)
            XCTAssertTrue(aktion.waitForExistence(timeout: 5), name)
            XCTAssertEqual(aktion.label, text, name)
            if name != "kontakt" { schliessen() }
        }
        // „Chat öffnen“ opens the chat.
        aktion.tap()
        XCTAssertTrue(app.staticTexts["Noch keine Nachrichten. Schreib die erste."].waitForExistence(timeout: 10))
        app.navigationBars.buttons.firstMatch.tap()
        for name in ["ich (du)", "blockiert", "doppelt"] {
            tippen(app.staticTexts[name].firstMatch)
            XCTAssertFalse(aktion.waitForExistence(timeout: 1), name)
        }
        bild("32-mitglieder")
        // Request from the list: „Angefragt“.
        tippen(app.staticTexts["neu"].firstMatch)
        XCTAssertTrue(aktion.waitForExistence(timeout: 5))
        aktion.tap()
        let angefragt = expectation(for: NSPredicate(format: "label == 'Angefragt' AND isEnabled == false"), evaluatedWith: aktion)
        wait(for: [angefragt], timeout: 5)
        schliessen()
        app.navigationBars.buttons.firstMatch.tap()

        // Further up: neither the bubble nor a message moves the history.
        let verlauf = app.scrollViews.firstMatch
        verlauf.swipeDown()
        verlauf.swipeDown()
        Thread.sleep(forTimeInterval: 2)
        let marke = try XCTUnwrap(app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Nachricht Nummer'"))
            .allElementsBoundByIndex.first { $0.isHittable })
        let name = marke.label
        let vorher = app.staticTexts[name].frame
        app.buttons["probe-tippen"].tap()
        Thread.sleep(forTimeInterval: 1)
        app.buttons["probe-neu"].tap()
        Thread.sleep(forTimeInterval: 1)
        XCTAssertEqual(app.staticTexts[name].frame.minY, vorher.minY, accuracy: 1, "reading further up stays in place")
    }

    /// BA-41: the first move to the end is left out (`CHAT_VERFEHLT`): the retry alone brings the end
    /// into view, and it leaves the history in place once the reader scrolls away.
    func testEndeVerfehlt() throws {
        app.launchEnvironment["CHAT_CHAT"] = "1"
        app.launchEnvironment["CHAT_VERFEHLT"] = "1"
        app.launch()
        XCTAssertTrue(app.staticTexts["Hallo zusammen"].waitForExistence(timeout: 20))
        ganzZuSehen("Hallo zusammen", "opening shows the end")
        app.buttons["probe-tippen"].tap()
        XCTAssertTrue(app.descendants(matching: .any)["tippblase"].firstMatch.waitForExistence(timeout: 5))
        ganzZuSehen("tippblase", "bubble after a missed move")

        let verlauf = app.scrollViews.firstMatch
        let beginn = Date()
        app.buttons["probe-neu"].tap()
        ganzZuSehen("Da ist sie", "message after a missed move")
        verlauf.swipeDown()
        // 30 checks, 300 ms apart, after 600 ms.
        XCTAssertLessThan(Date().timeIntervalSince(beginn), 9, "scrolled while the retry was still checking")
        let zeilen = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Nachricht Nummer'"))
        let marke = try XCTUnwrap(zeilen.allElementsBoundByIndex.first { $0.isHittable })
        let zeile = app.staticTexts[marke.label]
        var ort = zeile.frame.minY
        var ruht = false
        for _ in 0..<20 where !ruht {
            Thread.sleep(forTimeInterval: 0.2)
            let neu = zeile.frame.minY
            ruht = abs(neu - ort) < 0.5
            ort = neu
        }
        XCTAssertTrue(ruht, "history rests")
        let neue = app.staticTexts["Da ist sie"].firstMatch
        XCTAssertTrue(!neue.exists || neue.frame.maxY > eingabefeld.frame.minY + 48, "more than 48 points from the end")
        Thread.sleep(forTimeInterval: 3)
        XCTAssertEqual(zeile.frame.minY, ort, accuracy: 1, "the retry leaves the reader alone")
    }

    /// BA-41: large text, light and dark: chat with bubble, member sheet and member list; in an empty
    /// chat with the keyboard open the bubble comes into view too.
    func testGrosseSchrift() throws {
        app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityL"]
        app.launchEnvironment["CHAT_CHAT"] = "1"
        let blase = app.descendants(matching: .any)["tippblase"].firstMatch
        for dunkel in [false, true] {
            let fall = dunkel ? "dunkel" : "hell"
            app.launchEnvironment["CHAT_DUNKEL"] = dunkel ? "1" : "0"
            app.launch()
            XCTAssertTrue(app.staticTexts["Hallo zusammen"].waitForExistence(timeout: 20))
            app.buttons["probe-tippen"].tap()
            XCTAssertTrue(blase.waitForExistence(timeout: 5))
            Thread.sleep(forTimeInterval: 1)
            ganzZuSehen("tippblase", "large text, \(fall)")
            bild("33-gross-chat-\(fall)")
            app.buttons["Gruppeninfo"].tap()
            tippen(app.staticTexts["neu"].firstMatch)
            let aktion = app.buttons["mitglied-aktion"]
            XCTAssertTrue(aktion.waitForExistence(timeout: 5))
            XCTAssertEqual(aktion.label, "Als Kontakt hinzufügen")
            XCTAssertTrue(aktion.isHittable)
            Thread.sleep(forTimeInterval: 1)
            bild("34-gross-mitglied-\(fall)")
            app.buttons["Schließen"].tap()
            XCTAssertTrue(aktion.waitForNonExistence(timeout: 5))
            Thread.sleep(forTimeInterval: 1)
            bild("35-gross-mitglieder-\(fall)")
            app.terminate()
        }
        app.launchEnvironment["CHAT_LEER"] = "1"
        app.launch()
        XCTAssertTrue(app.staticTexts["Noch keine Nachrichten. Schreib die erste."].waitForExistence(timeout: 20))
        eingabefeld.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        app.buttons["probe-tippen"].tap()
        XCTAssertTrue(blase.waitForExistence(timeout: 5))
        Thread.sleep(forTimeInterval: 1)
        bild("36-gross-leer")
        ganzZuSehen("tippblase", "empty chat")
    }

    /// BA-41/T09 with real accounts (crates/klient/examples/gruppenprobe.rs): the app is added to the
    /// group of anna and ben, requests ben from the group, and sees ben type.
    func testGruppeEndeZuEnde() throws {
        guard let einladung = umgebung["CHAT_EINLADUNG_GRUPPE"], !einladung.isEmpty,
              let code = umgebung["CHAT_KONTAKTCODE_GRUPPE"] else { throw XCTSkip("keine Gruppenprobe") }
        app.launch()
        let ich = registrieren(einladung: einladung, bilder: false)
        kontaktPerCode(code, name: "anna", bilder: false)
        tab("Chats")
        // Added by anna while the app is open: the group and its lines arrive by themselves.
        let gruppe = app.staticTexts["Runde"].firstMatch
        XCTAssertTrue(gruppe.waitForExistence(timeout: 60))
        gruppe.tap()
        XCTAssertTrue(app.staticTexts["anna hat dich hinzugefügt"].waitForExistence(timeout: 30))
        XCTAssertTrue(app.staticTexts["Hallo aus der Runde"].waitForExistence(timeout: 30))
        // The line of the other two members: each sends the one in its own history into the group.
        for text in ["anna liest: Du hast \(ich) hinzugefügt", "ben liest: anna hat \(ich) hinzugefügt"] {
            XCTAssertTrue(app.staticTexts[text].waitForExistence(timeout: 30), text)
        }

        // Request from the sender name; ben accepts after a pause, the open sheet follows.
        let ben = app.buttons.matching(NSPredicate(format: "identifier == 'absender' AND label BEGINSWITH 'ben'")).firstMatch
        XCTAssertTrue(ben.waitForExistence(timeout: 10))
        ben.tap()
        let aktion = app.buttons["mitglied-aktion"]
        XCTAssertTrue(aktion.waitForExistence(timeout: 10))
        XCTAssertEqual(aktion.label, "Als Kontakt hinzufügen")
        aktion.tap()
        for (text, frist) in [("Angefragt", 15.0), ("Chat öffnen", 60.0)] {
            let stand = expectation(for: NSPredicate(format: "label == %@", text), evaluatedWith: aktion)
            wait(for: [stand], timeout: frist)
        }
        bild("37-gruppe-kontakt")
        app.buttons["Schließen"].tap()
        XCTAssertTrue(aktion.waitForNonExistence(timeout: 5))

        // ben types and the message takes the place of the bubble.
        let blase = app.descendants(matching: .any)["tippblase"].firstMatch
        let fertig = app.staticTexts.matching(NSPredicate(format: "label == 'Fertig getippt'"))
        func schreiben(_ text: String) {
            eingabefeld.tap()
            eingabefeld.typeText(text)
            app.buttons["senden"].tap()
            XCTAssertTrue(blase.waitForExistence(timeout: 40), "bubble after \(text)")
        }
        schreiben("1")
        XCTAssertEqual(blase.label, "ben tippt…")
        ganzZuSehen("tippblase", "bubble of a real account")
        XCTAssertTrue(fertig.firstMatch.waitForExistence(timeout: 40))
        XCTAssertTrue(blase.waitForNonExistence(timeout: 5))
        ganzZuSehen("Fertig getippt", "message of a real account")
        // ben types and stops: the bubble goes without a message.
        schreiben("2")
        XCTAssertTrue(blase.waitForNonExistence(timeout: 40))
        XCTAssertEqual(fertig.count, 1)
        bild("38-gruppe-ende")
        tippenZaehltNicht(gruppe)
        ohneLesebestaetigungen(gruppe)
    }

    /// Receipts on, chat closed: ben types, which changes neither preview nor unread count of the row.
    /// anna's message afterwards proves that the signal went out; only it counts.
    private func tippenZaehltNicht(_ gruppe: XCUIElement) {
        eingabefeld.tap()
        eingabefeld.typeText("3")
        app.buttons["senden"].tap()
        XCTAssertTrue(app.staticTexts["3"].waitForExistence(timeout: 10))
        chatVerlassen()
        XCTAssertTrue(gruppe.waitForExistence(timeout: 10))
        let zeile = app.cells.containing(NSPredicate(format: "label == 'Runde'")).firstMatch
        let ende = Date().addingTimeInterval(60)
        var proben = 0, ungueltig = 0
        var danach: [String]?
        while danach == nil, Date() < ende {
            guard let s = (try? zeile.snapshot()).flatMap({ Self.chatzeile(Self.texte($0), titel: "Runde") }) else {
                ungueltig += 1
                if ungueltig > 3 { XCTFail("no valid row, \(ungueltig) times in a row"); return }
                Thread.sleep(forTimeInterval: 0.2)
                continue
            }
            ungueltig = 0
            if s.contains(where: { $0.contains("anna sah") }) { danach = s; break }
            XCTAssertEqual(s, ["Runde", "Gruppe", "Du: 3", "<zeit>"], "typing changes the row")
            proben += 1
            Thread.sleep(forTimeInterval: 0.3)
        }
        XCTAssertGreaterThan(proben, 5, "row not watched while ben typed")
        guard let danach else { XCTFail("anna's message never came"); return }
        XCTAssertEqual(danach, ["Runde", "Gruppe", "anna: anna sah ben tippen 3", "<zeit>", "1 ungelesen"],
                       "exactly the message counts")
        bild("39-gruppe-ungelesen")
    }

    /// „Lesebestätigungen“ off: ben types (anna sees it), this app shows no bubble and stores nothing.
    private func ohneLesebestaetigungen(_ gruppe: XCUIElement) {
        tab("Einstellungen")
        let schalter = app.switches["lesebestaetigungen"].firstMatch
        XCTAssertTrue(schalter.waitForExistence(timeout: 20))
        schalterStellen(schalter, an: false)
        // The switch shows the stored value: it goes off only after the core has saved it.
        bild("40-lesebestaetigungen-aus")
        tab("Chats")
        XCTAssertTrue(gruppe.waitForExistence(timeout: 10))
        gruppe.tap()
        XCTAssertTrue(app.staticTexts["anna sah ben tippen 3"].waitForExistence(timeout: 20))
        // Typing with receipts on and the chat closed left nothing either.
        zeilenPruefen(von: "3", bis: "anna sah ben tippen 3", ["3", "<zeit>", "<status>", "<absender anna>", "anna sah ben tippen 3"])
        eingabefeld.tap()
        eingabefeld.typeText("4")
        app.buttons["senden"].tap()
        XCTAssertTrue(app.staticTexts["4"].waitForExistence(timeout: 10))
        let ende = Date().addingTimeInterval(60)
        var proben = 0, ungueltig = 0
        var fertig = false
        while !fertig, Date() < ende {
            guard let bild = try? app.snapshot(), Self.texte(bild).contains("4") else {
                ungueltig += 1
                if ungueltig > 3 { XCTFail("no snapshot with the chat, \(ungueltig) times in a row"); return }
                Thread.sleep(forTimeInterval: 0.2)
                continue
            }
            ungueltig = 0
            let texte = Self.texte(bild)
            XCTAssertFalse(Self.hat(bild, "tippblase") || Self.hat(bild, "tippt"), "typing shown with receipts off")
            XCTAssertFalse(texte.contains { $0.contains("tippt…") }, "\(texte)")
            fertig = texte.contains { $0.hasPrefix("anna sah") && $0.hasSuffix("4") }
                || texte.contains("anna sah nichts 4")
            proben += 1
            Thread.sleep(forTimeInterval: 0.2)
        }
        XCTAssertGreaterThan(proben, 5, "chat not watched while ben typed")
        XCTAssertTrue(app.staticTexts["anna sah ben tippen 4"].exists, "ben's signal did not go out")
        // Loaded again from the store: between „4“ and anna's message lies nothing.
        chatVerlassen()
        XCTAssertTrue(gruppe.waitForExistence(timeout: 10))
        gruppe.tap()
        XCTAssertTrue(app.staticTexts["anna sah ben tippen 4"].waitForExistence(timeout: 20))
        zeilenPruefen(von: "anna sah ben tippen 3", bis: "anna sah ben tippen 4",
                      ["anna sah ben tippen 3", "<zeit>", "4", "<zeit>", "<status>", "<absender anna>", "anna sah ben tippen 4"])
        bild("41-gruppe-ohne-lesebestaetigungen")
    }

    /// Everything the history shows from one text to the other, without exception: an extra row of any
    /// kind shows up at least with its time or its text. Both texts must be there exactly once in the whole
    /// history, otherwise all of it is compared (and reported). Waits for the names, which load after the messages.
    private func zeilenPruefen(von: String, bis: String, _ soll: [String]) {
        var ist: [String] = []
        let ende = Date().addingTimeInterval(10)
        repeat {
            ist = (try? app.snapshot()).map { Self.verlaufsteile($0, in: false) } ?? []
            let a = ist.indices.filter { ist[$0] == von }, b = ist.indices.filter { ist[$0] == bis }
            if a.count == 1, b.count == 1, a[0] < b[0] { ist = Array(ist[a[0]...b[0]]) }
            if ist == soll { return }
            Thread.sleep(forTimeInterval: 0.3)
        } while Date() < ende
        XCTAssertEqual(ist, soll, "rows from \(von) to \(bis)")
    }

    /// Labels inside the history in order; time, send state and sender name as placeholders.
    private static func verlaufsteile(_ e: XCUIElementSnapshot, in verlauf: Bool, ueber: String = "") -> [String] {
        let drin = verlauf || e.elementType == .scrollView
        if drin, e.identifier == "sendestatus" { return ["<status>"] }
        if drin, e.identifier == "absender" {
            return ["<absender \(e.label.prefix { $0.isLetter || $0.isNumber || $0 == "-" })>"]
        }
        let zeit = e.label.range(of: #"^\d\d:\d\d( · .*)?$"#, options: .regularExpression) != nil
        // A wrapper repeating the label of its parent is the same text.
        let eigen = drin && !e.label.isEmpty && e.label != ueber ? [zeit ? "<zeit>" : e.label] : []
        return eigen + e.children.flatMap { verlaufsteile($0, in: drin, ueber: e.label) }
    }

    /// The fields of a chat row from its combined label („Runde, Gruppe, Du: 3, 06:03, 1 ungelesen“), time as
    /// placeholder; labels of the row that are not one of these fields follow at the end. nil = no complete row.
    private static func chatzeile(_ texte: [String], titel: String) -> [String]? {
        guard let ganz = texte.first(where: { $0.hasPrefix(titel + ", ") }) else { return nil }
        let felder = ganz.components(separatedBy: ", ")
        let fremd = texte.filter { $0 != ganz && !felder.contains($0) }
        return (felder + fremd).map {
            $0.range(of: #"^(\d\d:\d\d|\d\d\.\d\d\.\d\d)$"#, options: .regularExpression) != nil ? "<zeit>" : $0
        }
    }

    private func chatVerlassen() {
        app.navigationBars.buttons.firstMatch.tap()
        _ = app.keyboards.firstMatch.waitForNonExistence(timeout: 5)
    }

    private static func texte(_ e: XCUIElementSnapshot) -> [String] {
        (e.label.isEmpty ? [] : [e.label]) + e.children.flatMap(texte)
    }

    private static func hat(_ e: XCUIElementSnapshot, _ kennung: String) -> Bool {
        e.identifier == kennung || e.children.contains { hat($0, kennung) }
    }

    /// The element with this identifier or text lies completely in the visible history: below the title
    /// bar, above the input bar (what lies behind it still counts as „hittable“). All frames of a sample
    /// come from one snapshot, so an element that just vanished does not pass.
    /// Samples by hand: a predicate expectation may look only once or twice on a slow simulator; the
    /// samples show whether the view itself was late.
    private func ganzZuSehen(_ gesucht: String, _ fall: String) {
        let beginn = Date()
        var orte: [String] = []
        repeat {
            let (ort, sichtbar) = lage(gesucht)
            if sichtbar {
                if !orte.isEmpty { print("\(fall): in view after \(orte)") }
                return
            }
            orte.append(String(format: "%.1f s: ", Date().timeIntervalSince(beginn)) + ort)
            Thread.sleep(forTimeInterval: 0.2)
        } while Date().timeIntervalSince(beginn) < 5 || orte.count < 5
        XCTFail("\(fall): not in the visible history: \(orte)")
    }

    private func lage(_ gesucht: String) -> (String, Bool) {
        guard let wurzel = try? app.snapshot() else { return ("no snapshot", false) }
        var treffer: [(rahmen: CGRect, verlauf: CGRect)] = []
        var eingabe: CGRect?
        var leiste: CGRect?
        func gehen(_ e: XCUIElementSnapshot, _ verlauf: CGRect?) {
            let verlauf = e.elementType == .scrollView ? e.frame : verlauf
            if e.identifier == "eingabe" { eingabe = e.frame }
            if e.elementType == .navigationBar { leiste = e.frame }
            if let verlauf, e.identifier == gesucht || (e.elementType == .staticText && e.label == gesucht) {
                treffer.append((e.frame, verlauf))
            }
            for k in e.children { gehen(k, verlauf) }
        }
        gehen(wurzel, nil)
        guard let eingabe, let leiste else { return ("no input or title bar", false) }
        guard let t = treffer.first else { return ("missing", false) }
        let oben = max(t.verlauf.minY, leiste.maxY), unten = min(t.verlauf.maxY, eingabe.minY)
        let r = t.rahmen
        let passt = !r.isEmpty && r.minY >= oben - 1 && r.maxY <= unten + 1
            && r.minX >= t.verlauf.minX - 1 && r.maxX <= t.verlauf.maxX + 1
        return ("\(r) in \(oben)...\(unten)", passt)
    }

    /// BA-41: the dots of the typing bubble move, and stand still with „Bewegung reduzieren“.
    func testTipppunkte() throws {
        addTeardownBlock { try? Self.bewegungReduzieren(false) }
        app.launchEnvironment["CHAT_CHAT"] = "1"
        app.launchEnvironment["CHAT_PUNKTE"] = "1"
        for ruhig in [false, true] {
            try Self.bewegungReduzieren(ruhig)
            app.launch()
            let blase = app.descendants(matching: .any)["tippblase"].firstMatch
            XCTAssertTrue(app.buttons["probe-tippen"].waitForExistence(timeout: 20))
            app.buttons["probe-tippen"].tap()
            XCTAssertTrue(blase.waitForExistence(timeout: 10))
            Thread.sleep(forTimeInterval: 1)
            let rahmen = blase.frame
            XCTAssertLessThanOrEqual(rahmen.maxY, eingabefeld.frame.minY, "bubble above the input bar")
            var bilder: [XCUIScreenshot] = []
            for _ in 0..<12 {
                bilder.append(XCUIScreen.main.screenshot())
                Thread.sleep(forTimeInterval: 0.13)
            }
            let s = try schwankung(bilder, rahmen)
            if ruhig {
                XCTAssertLessThanOrEqual(s, 2, "dots stand still")
            } else {
                XCTAssertGreaterThan(s, 8, "dots move")
            }
            app.terminate()
        }
    }

    /// Sets the real accessibility setting of the simulator (no public API; the test runner lives in the
    /// same simulator as the app).
    private static func bewegungReduzieren(_ an: Bool) throws {
        typealias Setzen = @convention(c) (Bool) -> Void
        let bibliothek = try XCTUnwrap(dlopen("/usr/lib/libAccessibility.dylib", RTLD_NOW))
        let zeiger = try XCTUnwrap(dlsym(bibliothek, "_AXSSetReduceMotionEnabled"))
        unsafeBitCast(zeiger, to: Setzen.self)(an)
    }

    private func pulsPruefen(reduziert: Bool, _ fall: String) throws {
        let marke = app.staticTexts[reduziert ? "bewegung-reduziert" : "bewegung-normal"]
        XCTAssertTrue(marke.waitForExistence(timeout: 20), "app sees the setting: \(fall)")
        Thread.sleep(forTimeInterval: 1)
        let elemente = ["geruest", "sendende-blase"].map { app.descendants(matching: .any)[$0].firstMatch }
        for e in elemente { XCTAssertTrue(e.exists, fall) }
        let rahmen = elemente.map(\.frame)
        // Longer than one direction of the pulse (0.8 s).
        var bilder: [XCUIScreenshot] = []
        let ende = Date().addingTimeInterval(2.5)
        while Date() < ende || bilder.count < 8 {
            bilder.append(XCUIScreen.main.screenshot())
            Thread.sleep(forTimeInterval: 0.13)
        }
        for (name, r) in zip(["skeleton", "bubble"], rahmen) {
            let s = try schwankung(bilder, r)
            if reduziert {
                XCTAssertLessThanOrEqual(s, 2, "\(name) is static: \(fall)")
            } else {
                XCTAssertGreaterThan(s, 8, "\(name) pulses: \(fall)")
            }
        }
    }

    /// Largest change of one pixel (0…255) inside `rahmen` over all screenshots.
    private func schwankung(_ bilder: [XCUIScreenshot], _ rahmen: CGRect) throws -> Int {
        var kleinste: [UInt8] = [], groesste: [UInt8] = []
        for b in bilder {
            let massstab = b.image.scale
            let ausschnitt = CGRect(x: rahmen.minX * massstab, y: rahmen.minY * massstab,
                                    width: rahmen.width * massstab, height: rahmen.height * massstab).integral
            let bild = try XCTUnwrap(b.image.cgImage?.cropping(to: ausschnitt))
            var pixel = [UInt8](repeating: 0, count: bild.width * bild.height)
            try pixel.withUnsafeMutableBytes { p in
                let c = try XCTUnwrap(CGContext(data: p.baseAddress, width: bild.width, height: bild.height,
                                                bitsPerComponent: 8, bytesPerRow: bild.width,
                                                space: CGColorSpaceCreateDeviceGray(),
                                                bitmapInfo: CGImageAlphaInfo.none.rawValue))
                c.draw(bild, in: CGRect(x: 0, y: 0, width: bild.width, height: bild.height))
            }
            if kleinste.isEmpty { (kleinste, groesste) = (pixel, pixel) }
            XCTAssertEqual(pixel.count, kleinste.count)
            for i in pixel.indices {
                kleinste[i] = min(kleinste[i], pixel[i])
                groesste[i] = max(groesste[i], pixel[i])
            }
        }
        return zip(groesste, kleinste).map { Int($0) - Int($1) }.max() ?? 0
    }

    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    private var eingabefeld: XCUIElement {
        app.textViews["eingabe"].exists ? app.textViews["eingabe"] : app.textFields["eingabe"]
    }

    /// BA-34/T10 (AE-23): tapping „Neue Nachricht“ returns to the open chat with the new messages.
    private func mitteilungAntippen() {
        XCTContext.runActivity(named: "Mitteilung antippen") { _ in
            eingabefeld.tap()
            eingabefeld.typeText("Zweite aus dem Simulator")
            app.buttons["senden"].tap()
            XCTAssertTrue(sichtbar("Zweite aus dem Simulator").waitForExistence(timeout: 3))
            XCTAssertFalse(app.staticTexts["getippt-geladen"].exists)
            XCUIDevice.shared.press(.home)
            let mitteilung = springboard.descendants(matching: .any)
                .matching(NSPredicate(format: "label CONTAINS %@", "Neue Nachricht")).firstMatch
            XCTAssertTrue(mitteilung.waitForExistence(timeout: 20), "Mitteilung fehlt")
            mitteilung.tap()
            XCTAssertTrue(app.wait(for: .runningForeground, timeout: 15))
            // Set only by the tap handler; the reply alone could come from a normal update.
            XCTAssertTrue(app.staticTexts["getippt-geladen"].waitForExistence(timeout: 60),
                          "Offener Chat nicht neu geladen")
            XCTAssertTrue(sichtbar("Antwort: Zweite aus dem Simulator").waitForExistence(timeout: 60))
            XCTAssertTrue(eingabefeld.exists, "Chat nicht mehr offen")
            bild("mitteilung-angetippt")
        }
    }

    /// BA-30 (AE-21): notification settings reachable from the settings, sound choice sticks.
    private func benachrichtigungen() {
        XCTContext.runActivity(named: "Benachrichtigungen") { _ in
            // Comes from „Verbindungsprobleme“: back to the settings first.
            app.navigationBars.buttons.firstMatch.tap()
            tippen(app.buttons["benachrichtigungen-oeffnen"])
            XCTAssertTrue(app.switches["benachrichtigungen-an"].waitForExistence(timeout: 5))
            XCTAssertEqual(app.switches["benachrichtigungen-an"].value as? String, "1")
            // UserDefaults survive CHAT_ZURUECKSETZEN: switch away and back to the default.
            for (neu, alt) in [("standard", "eigen"), ("eigen", "standard")] {
                tippen(app.buttons["ton-\(neu)"])
                let gewaehlt = XCTNSPredicateExpectation(predicate: NSPredicate(format: "isSelected == true"),
                                                         object: app.buttons["ton-\(neu)"])
                XCTAssertEqual(XCTWaiter().wait(for: [gewaehlt], timeout: 5), .completed)
                XCTAssertFalse(app.buttons["ton-\(alt)"].isSelected)
            }
            bild("benachrichtigungen")
        }
    }

    /// AE-20 (BA-29): peer warning banner, delete for everyone, Löschdauer with unsaved-changes notice.
    private func warnungLoeschenUndRegel() {
        XCTContext.runActivity(named: "Warnung, Löschen, Löschdauer") { _ in
            // gegenstelle runs with GEGENSTELLE_OHNE_SCHUTZ=1 (build/testumgebung.sh).
            let warnung = app.descendants(matching: .any)["warnung-bildschirmschutz"]
            XCTAssertTrue(warnung.waitForExistence(timeout: 60), "Warnbanner fehlt")
            XCTAssertTrue(sichtbar("Dein Kontakt hat keinen Screenshot-Schutz").exists)
            bild("10b-warnung")
            app.buttons["warnung-info-bildschirmschutz"].tap()
            XCTAssertTrue(app.alerts.firstMatch.waitForExistence(timeout: 5))
            app.alerts.firstMatch.buttons["OK"].tap()

            let eigene = sichtbar("Hallo aus dem Simulator")
            XCTAssertTrue(eigene.exists)
            eigene.press(forDuration: 1.2)
            let menue = app.buttons["fuer-alle-loeschen"].firstMatch
            XCTAssertTrue(menue.waitForExistence(timeout: 5))
            menue.tap()
            let ja = app.buttons["loeschen-bestaetigen"].firstMatch
            XCTAssertTrue(ja.waitForExistence(timeout: 5))
            bild("10c-loeschen")
            ja.tap()
            XCTAssertTrue(eigene.waitForNonExistence(timeout: 30), "Nachricht nicht gelöscht")

            // Löschdauer: change, „Abbrechen“ asks, „Speichern“ confirms and closes.
            app.buttons["regel-oeffnen"].tap()
            let speichern = app.buttons["regel-speichern"]
            XCTAssertTrue(speichern.waitForExistence(timeout: 10))
            app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Nach dem Lesen löschen nach")).firstMatch.tap()
            let stunde = app.buttons["1 Stunde"].firstMatch
            XCTAssertTrue(stunde.waitForExistence(timeout: 5))
            stunde.tap()
            app.buttons["Abbrechen"].firstMatch.tap()
            XCTAssertTrue(sichtbar("Ungespeicherte Änderungen – speichern oder verwerfen?").waitForExistence(timeout: 5))
            bild("10d-ungespeichert")
            app.sheets.buttons["Speichern"].firstMatch.tap()
            XCTAssertTrue(app.descendants(matching: .any)["regel-gespeichert"].waitForExistence(timeout: 30))
            XCTAssertTrue(speichern.waitForNonExistence(timeout: 10), "Bogen bleibt offen")
            XCTAssertTrue(app.buttons["regel-oeffnen"].label.contains("1 Stunde nach dem Lesen"), "Löschdauer nicht übernommen")
        }
    }

    /// D-34: Tor is always on – the settings show the card without a switch.
    private func torOhneSchalter() {
        XCTContext.runActivity(named: "Tor ohne Schalter") { _ in
            // The multi-line chat input keeps the keyboard (return adds a line) and it covers the
            // tab bar: leave the chat via the back button first.
            if tastaturOffen, app.navigationBars.buttons.firstMatch.exists {
                app.navigationBars.buttons.firstMatch.tap()
                _ = app.keyboards.firstMatch.waitForNonExistence(timeout: 5)
            }
            tab("Einstellungen")
            let karte = app.descendants(matching: .any)["tor"]
            XCTAssertTrue(karte.waitForExistence(timeout: 10))
            XCTAssertEqual(app.switches.matching(identifier: "tor").count, 0, "Schalter „Über Tor verbinden“ noch da")
            XCTAssertFalse(app.staticTexts["Über Tor verbinden"].exists)
            hinscrollen(app.buttons["verbindungsprobleme-oeffnen"])
            bild("tor-karte")
            // T09: troubleshooting screen also in settings, German help and retry.
            tippen(app.buttons["verbindungsprobleme-oeffnen"])
            XCTAssertTrue(app.descendants(matching: .any)["verbindungsprobleme"].waitForExistence(timeout: 5))
            XCTAssertTrue(app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "Datum und Uhrzeit")).firstMatch.exists)
            XCTAssertTrue(app.buttons["tor-erneut"].exists)
            bild("verbindungsprobleme")
            hinscrollen(app.buttons["tor-erneut"])
            bild("verbindungsprobleme-unten")
        }
    }

    /// AE-16: with the window-level screen protection on, taps still work; the screenshot
    /// `bildschutz-an` must show no content (checked in the layout review).
    func testBildschutzAn() throws {
        app.launchEnvironment["CHAT_BILDSCHUTZ"] = "1"
        app.launch()
        XCTAssertTrue(app.staticTexts["willkommen"].waitForExistence(timeout: 30))
        app.buttons["Konto erstellen"].tap()
        XCTAssertTrue(sichtbar("Möchtest du Benachrichtigungen?").waitForExistence(timeout: 5))
        bild("bildschutz-an")
    }

    /// AU-10: same protection layers, not blanked – the screenshot `bildschutz-layout` must show
    /// the screen in place (it was drawn shifted by half a screen).
    func testBildschutzLayout() throws {
        app.launchEnvironment["CHAT_BILDSCHUTZ"] = "sichtbar"
        app.launch()
        XCTAssertTrue(app.staticTexts["willkommen"].waitForExistence(timeout: 30))
        bild("bildschutz-layout-1")
        app.buttons["Konto erstellen"].tap()
        XCTAssertTrue(sichtbar("Möchtest du Benachrichtigungen?").waitForExistence(timeout: 5))
        bild("bildschutz-layout-2")
    }

    /// FE-01: with screen protection on, the app crashed when it was closed. Background and
    /// foreground twice: the app must keep running (no relaunch, same screen).
    func testBildschutzHintergrund() throws {
        app.launchEnvironment["CHAT_BILDSCHUTZ"] = "1"
        app.launch()
        XCTAssertTrue(app.staticTexts["willkommen"].waitForExistence(timeout: 30))
        app.buttons["Konto erstellen"].tap()
        XCTAssertTrue(sichtbar("Möchtest du Benachrichtigungen?").waitForExistence(timeout: 5))
        for _ in 0..<2 {
            XCUIDevice.shared.press(.home)
            XCTAssertTrue(app.wait(for: .runningBackground, timeout: 10) || app.state == .runningBackgroundSuspended,
                          "App nicht im Hintergrund (abgestürzt?): \(app.state.rawValue)")
            sleep(3)
            XCTAssertNotEqual(app.state, .notRunning, "App im Hintergrund abgestürzt")
            app.activate()
            XCTAssertTrue(app.wait(for: .runningForeground, timeout: 10))
            XCTAssertTrue(sichtbar("Möchtest du Benachrichtigungen?").waitForExistence(timeout: 5),
                          "App wurde neu gestartet statt fortgesetzt")
        }
    }

    // MARK: Steps

    /// App Store screenshots (BA-23/T09): fresh account, demo partner „lena“ with natural
    /// German messages, no keyboard and no codes on screen. build/ios_eintragsbilder.sh picks
    /// the `eintrag-*` images of the 6.9″ simulator.
    func testEintragsbilder() throws {
        guard let einladung = umgebung["CHAT_EINLADUNG_EINTRAG"], let code = umgebung["CHAT_KONTAKTCODE_LENA"] else {
            throw XCTSkip("keine Vorführ-Umgebung")
        }
        app.launch()
        registrieren(einladung: einladung, bilder: false)
        XCTContext.runActivity(named: "Kontakt lena") { _ in
            tab("Kontakte")
            app.buttons["per-code"].tap()
            let feld = app.textFields["kontaktcode"]
            XCTAssertTrue(feld.waitForExistence(timeout: 5))
            feld.tap()
            feld.typeText(code)
            app.buttons["einloesen"].tap()
            XCTAssertTrue(sichtbar("lena ist jetzt dein Kontakt.").waitForExistence(timeout: 30))
        }
        XCTContext.runActivity(named: "Chatliste und Chat") { _ in
            tab("Chats")
            let zeile = app.staticTexts["lena"].firstMatch
            XCTAssertTrue(zeile.waitForExistence(timeout: 30))
            // Wait until both greetings and the one-time message arrived.
            zeile.tap()
            XCTAssertTrue(app.buttons["einmal-oeffnen"].firstMatch.waitForExistence(timeout: 60))
            XCTAssertTrue(sichtbar("Ich bring Salat mit, du die Getränke? 🙂").waitForExistence(timeout: 30))
            let eingabe = app.textViews["eingabe"].exists ? app.textViews["eingabe"] : app.textFields["eingabe"]
            eingabe.tap()
            eingabe.typeText("Klar, ich bin dabei! Ich bring Limo und Wasser mit.")
            app.buttons["senden"].tap()
            XCTAssertTrue(sichtbar("Super, dann bis Samstag! 👋").waitForExistence(timeout: 60))
            keyboardZu()
            bild("eintrag-2-chat")
            app.buttons["einmal-oeffnen"].firstMatch.tap()
            XCTAssertTrue(app.staticTexts["einmal-text"].waitForExistence(timeout: 20))
            bild("eintrag-3-einmal")
            app.buttons["einmal-schliessen"].tap()
            XCTAssertTrue(sichtbar("Einmal-Nachricht – geöffnet").waitForExistence(timeout: 10))
            app.navigationBars.buttons.firstMatch.tap()
            XCTAssertTrue(app.staticTexts["lena"].firstMatch.waitForExistence(timeout: 10))
            bild("eintrag-1-chatliste")
        }
        XCTContext.runActivity(named: "Persönlich hinzufügen") { _ in
            // Unscrolled screen (nothing under the bars): own contact QR code for in-person verification.
            tab("Kontakte")
            let qr = app.buttons["Persönlich (QR)"].firstMatch
            // The tab may still show the code screen from adding lena: go back to the list first.
            if !qr.waitForExistence(timeout: 3) { app.navigationBars.buttons.firstMatch.tap() }
            XCTAssertTrue(qr.waitForExistence(timeout: 5))
            qr.tap()
            let gueltig = app.staticTexts.containing(NSPredicate(format: "label BEGINSWITH 'Gültig bis'")).firstMatch
            XCTAssertTrue(gueltig.waitForExistence(timeout: 20))
            bild("eintrag-4-persoenlich")
        }
    }

    /// Hides the chat keyboard by dragging the message list down (scrollDismissesKeyboard).
    private func keyboardZu() {
        guard tastaturOffen else { return }
        let fenster = app.windows.firstMatch
        fenster.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3))
            .press(forDuration: 0.05, thenDragTo: fenster.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.8)))
        _ = app.keyboards.firstMatch.waitForNonExistence(timeout: 5)
        if tastaturOffen { tastaturWeg() }
        XCTAssertFalse(tastaturOffen, "Tastatur noch offen")
    }

    /// Returns the user name.
    @discardableResult
    private func registrieren(einladung: String? = nil, bilder: Bool = true) -> String {
        let benutzer = "ui\(Int.random(in: 10000...99999))"
        let bild: (String) -> Void = { n in if bilder { self.bild(n) } }
        XCTContext.runActivity(named: "Registrierung") { _ in
            XCTAssertTrue(app.staticTexts["willkommen"].waitForExistence(timeout: 30))
            bild("01-willkommen")
            app.buttons["Konto erstellen"].tap()
            XCTAssertTrue(sichtbar("Möchtest du Benachrichtigungen?").waitForExistence(timeout: 5))
            bild("02-benachrichtigungen")
            app.buttons["Nein, danke"].tap()
            XCTAssertTrue(sichtbar("Gut zu wissen").waitForExistence(timeout: 5))
            bild("03-hinweise")
            XCTAssertTrue(app.descendants(matching: .any)["tor-hinweis"].exists, "Tor-Hinweis fehlt")
            app.buttons["Verstanden, weiter"].tap()

            let feld = app.textFields["einladung"]
            XCTAssertTrue(feld.waitForExistence(timeout: 5))
            feld.tap()
            feld.typeText(einladung ?? umgebung["CHAT_EINLADUNG"] ?? "")
            let name = app.textFields["benutzername"]
            name.tap()
            name.typeText(benutzer)
            XCTAssertTrue(sichtbar("Verfügbar.").waitForExistence(timeout: 15))
            // AE-20: no-real-name hint at the username.
            XCTAssertTrue(app.staticTexts["klarnamen-hinweis"].exists, "Klarnamen-Hinweis fehlt")
            let pass = app.descendants(matching: .any)["passphrase"]
            let text = (pass.value as? String) ?? ""
            let teile = text.split(separator: " ").map(String.init)
            XCTAssertEqual(teile.count, 13, "12 Wörter und eine Zahl")
            // AE-17/D-35: copy button with the 60-second hint.
            XCTAssertTrue(sichtbar("Wird nach 60 Sekunden aus der Zwischenablage gelöscht.").exists)
            tippen(app.buttons["passphrase-kopieren"])
            XCTAssertTrue(app.descendants(matching: .any)["passphrase-kopiert"].waitForExistence(timeout: 3))
            bild("04-formular")
            schalterAn(app.switches["verstanden"])
            tippen(app.buttons["weiter"])

            XCTAssertTrue(sichtbar("Hast du sie gespeichert?").waitForExistence(timeout: 5))
            // AE-20: wrong answers lead back to the form, scrolled to the error.
            let falschZahl = app.textFields["antwort-zahl"]
            tippen(falschZahl)
            falschZahl.typeText("0")
            for i in 0..<12 {
                let f = app.textFields["antwort-\(i)"]
                if f.exists {
                    tippen(f)
                    f.typeText("falsch")
                }
            }
            hinscrollen(app.buttons["erstellen"])
            tippen(app.buttons["erstellen"])
            let fehler = app.staticTexts["fehler"].firstMatch
            XCTAssertTrue(fehler.waitForExistence(timeout: 10))
            wait(for: [expectation(for: NSPredicate(format: "isHittable == true"), evaluatedWith: fehler)], timeout: 5)
            bild("05a-fehler")
            tippen(app.buttons["weiter"])
            XCTAssertTrue(sichtbar("Hast du sie gespeichert?").waitForExistence(timeout: 5))
            let zahl = teile.first { Int($0) != nil } ?? ""
            let woerter = teile.filter { $0 != zahl }
            let zahlFeld = app.textFields["antwort-zahl"]
            tippen(zahlFeld)
            zahlFeld.typeText(zahl)
            for i in 0..<woerter.count {
                let f = app.textFields["antwort-\(i)"]
                if f.exists {
                    tippen(f)
                    f.typeText(woerter[i])
                }
            }
            bild("05-abfrage")
            // T12: consent note with the terms link right above the button.
            let zustimmung = app.descendants(matching: .any)["zustimmung"]
            XCTAssertTrue(zustimmung.exists, "Hinweis auf die Nutzungsbedingungen fehlt")
            hinscrollen(app.buttons["erstellen"])
            bild("05b-zustimmung")
            tippen(app.buttons["erstellen"])

            XCTAssertTrue(app.staticTexts["einfuehrung-schritt"].waitForExistence(timeout: 60), "Konto erstellt")
            // The phase change cross-fades; wait until the recall screen is gone before the screenshot.
            _ = sichtbar("Hast du sie gespeichert?").waitForNonExistence(timeout: 5)
            bild("06-einfuehrung")
            // One tap per step; wait for the step label to change, a tap during the
            // transition is otherwise lost.
            let schritt = app.staticTexts["einfuehrung-schritt"]
            for n in 1...3 {
                guard schritt.waitForExistence(timeout: 5) else { break }
                XCTAssertTrue(app.descendants(matching: .staticText)
                    .matching(NSPredicate(format: "label BEGINSWITH %@", "Schritt \(n) von"))
                    .firstMatch.waitForExistence(timeout: 5), "Schritt \(n)")
                tippen(app.buttons["einfuehrung-weiter"])
            }
            XCTAssertTrue(app.tabBars.buttons["Chats"].waitForExistence(timeout: 10))
            bild("07-chats-leer")
        }
        return benutzer
    }

    private func kontaktPerCode(_ vorgabe: String? = nil, name: String = "gegenstelle", bilder: Bool = true) {
        XCTContext.runActivity(named: "Kontakt per Code") { _ in
            // FE-15: an opened invite link fills the code in and redeems nothing by itself.
            let code = vorgabe ?? umgebung["CHAT_KONTAKTCODE"] ?? ""
            XCUIDevice.shared.system.open(URL(string: "mmdchat://einladung/kontakt/\(code)")!)
            let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
            let oeffnen = springboard.buttons.matching(NSPredicate(format: "label IN {'Öffnen', 'Open'}")).firstMatch
            if oeffnen.waitForExistence(timeout: 5) { oeffnen.tap() }
            let feld = app.textFields["kontaktcode"]
            XCTAssertTrue(feld.waitForExistence(timeout: 10))
            XCTAssertEqual(feld.value as? String, code)
            XCTAssertFalse(sichtbar("\(name) ist jetzt dein Kontakt.").exists)
            app.buttons["einloesen"].tap()
            XCTAssertTrue(sichtbar("\(name) ist jetzt dein Kontakt.").waitForExistence(timeout: 30))
            if bilder { bild("08-kontakt") }
        }
    }

    private func nachricht() {
        XCTContext.runActivity(named: "Nachricht") { _ in
            tab("Chats")
            let zeile = app.staticTexts["gegenstelle"].firstMatch
            XCTAssertTrue(zeile.waitForExistence(timeout: 20))
            bild("09-chatliste")
            zeile.tap()
            let eingabe = app.descendants(matching: .any)["eingabe"].firstMatch
            XCTAssertTrue(eingabe.waitForExistence(timeout: 10))
            eingabe.tap()
            eingabe.typeText("Hallo aus dem Simulator")
            app.buttons["senden"].tap()
            // Optimistic sending (AE-23): bubble at once, the field is free for the next message.
            XCTAssertTrue(sichtbar("Hallo aus dem Simulator").waitForExistence(timeout: 3), "Nachricht erscheint nicht sofort")
            eingabe.typeText("Los")
            XCTAssertEqual(eingabe.value as? String, "Los", "Eingabe nicht frei")
            XCTAssertTrue(app.buttons["senden"].isEnabled)
            eingabe.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 3))
            XCTAssertTrue(sichtbar("Antwort: Hallo aus dem Simulator").waitForExistence(timeout: 60))
            // The partner has read it: two ticks.
            let gelesen = app.descendants(matching: .any).matching(identifier: "sendestatus")
                .matching(NSPredicate(format: "label == %@", "Gelesen")).firstMatch
            XCTAssertTrue(gelesen.waitForExistence(timeout: 60), "Lesebestätigung fehlt")
            // Skeletons end; with the draft empty the microphone replaces „Senden“ (BA-31).
            XCTAssertTrue(app.descendants(matching: .any)["geruest"].waitForNonExistence(timeout: 15),
                          "Ladeanzeige bleibt stehen")
            XCTAssertEqual(app.buttons["aufnehmen"].label, "Sprachnachricht aufnehmen")
            bild("10-chat")
        }
    }

    private func einmal() {
        XCTContext.runActivity(named: "Einmal-Nachricht") { _ in
            // Received one-time message: placeholder, open once, gone after closing.
            let oeffnen = app.buttons["einmal-oeffnen"].firstMatch
            XCTAssertTrue(oeffnen.waitForExistence(timeout: 60))
            XCTAssertTrue(oeffnen.label.contains("Einmal-Nachricht – antippen zum Öffnen"))
            XCTAssertFalse(sichtbar("Geheim von der Gegenstelle").exists)
            oeffnen.tap()
            XCTAssertTrue(app.staticTexts["einmal-text"].waitForExistence(timeout: 20))
            XCTAssertEqual(app.staticTexts["einmal-text"].label, "Geheim von der Gegenstelle")
            bild("11-einmal-offen")
            app.buttons["einmal-schliessen"].tap()
            XCTAssertTrue(sichtbar("Einmal-Nachricht – geöffnet").waitForExistence(timeout: 10))
            XCTAssertFalse(sichtbar("Geheim von der Gegenstelle").exists)

            // Sending one: the honest note, then the partner opens it.
            app.buttons["einmal"].tap()
            XCTAssertTrue(app.descendants(matching: .any)["einmal-hinweis"].waitForExistence(timeout: 5))
            bild("12-einmal-senden")
            let eingabe = app.textViews["eingabe"].exists ? app.textViews["eingabe"] : app.textFields["eingabe"]
            eingabe.tap()
            eingabe.typeText("Nur einmal lesbar")
            app.buttons["senden"].tap()
            XCTAssertTrue(sichtbar("Einmal gelesen").waitForExistence(timeout: 60))
            XCTAssertFalse(sichtbar("Nur einmal lesbar").exists, "der Absender behält keine Kopie")
            bild("13-einmal-gelesen")
        }
    }

    // MARK: Helpers

    /// Visible text, case-insensitive: section headings (`.abschnitt()`) are shown in capitals,
    /// and the accessibility label carries the capitalised form.
    private func sichtbar(_ t: String) -> XCUIElement {
        app.staticTexts.matching(NSPredicate(format: "label ==[c] %@", t)).firstMatch
    }

    /// The simulator sometimes keeps a closed keyboard in the element tree, below the screen.
    private var tastaturOffen: Bool {
        let t = app.keyboards.firstMatch
        return t.exists && t.frame.minY < app.windows.firstMatch.frame.maxY - 1
    }

    /// Closes the keyboard with its return key: it covers the tab bar and the lower half of
    /// forms, and its suggestion bar swallows swipes meant for the page.
    private func tastaturWeg() {
        guard tastaturOffen else { return }
        let taste = app.keyboards.buttons.matching(NSPredicate(
            format: "label ==[c] 'return' OR label ==[c] 'done' OR label ==[c] 'go' OR label ==[c] 'fertig' OR label ==[c] 'öffnen' OR identifier ==[c] 'return'"
        )).firstMatch
        if taste.exists { taste.tap() }
        _ = app.keyboards.firstMatch.waitForNonExistence(timeout: 3)
    }

    /// Scrolls the page until the element can be tapped (long forms on the iPhone SE).
    private func hinscrollen(_ e: XCUIElement) {
        XCTAssertTrue(e.waitForExistence(timeout: 5))
        tastaturWeg()
        let fenster = app.windows.firstMatch
        // Page content scrolls behind the title bar, still counts as "hittable" there, and the
        // tap then lands on the bar (toolbar buttons never go through this helper).
        let leiste = app.navigationBars.firstMatch
        let oben = leiste.exists ? leiste.frame.maxY : fenster.frame.minY
        var runden = 0
        var vorher: CGFloat?
        // "Hittable" is already true with one visible point; keep it clear of the bottom edge.
        while (!e.isHittable || e.frame.minY < oben || e.frame.maxY > fenster.frame.maxY - 100) && runden < 20 {
            // Reachable and the last drag moved nothing: end of the page.
            if e.isHittable, let v = vorher, abs(v - e.frame.minY) < 1 { break }
            vorher = e.frame.minY
            // Towards the element, and held at the end: a fling would carry it past the window.
            let darueber = e.frame.midY < fenster.frame.midY
            fenster.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: darueber ? 0.3 : 0.75))
                .press(forDuration: 0.05,
                       thenDragTo: fenster.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: darueber ? 0.75 : 0.3)),
                       withVelocity: .default, thenHoldForDuration: 0.2)
            runden += 1
        }
        XCTAssertTrue(e.isHittable, "nicht erreichbar: \(e)")
    }

    private func tab(_ name: String) {
        tastaturWeg()
        app.tabBars.buttons[name].firstMatch.tap()
    }

    private func tippen(_ e: XCUIElement) {
        hinscrollen(e)
        e.tap()
    }

    private func schalterAn(_ s: XCUIElement) { schalterStellen(s, an: true) }

    private func schalterStellen(_ s: XCUIElement, an: Bool) {
        let soll = an ? "1" : "0"
        hinscrollen(s)
        if (s.value as? String) != soll {
            let knopf = s.switches.firstMatch
            if knopf.exists && knopf.isHittable {
                knopf.tap()
            } else {
                s.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.5)).tap()
            }
        }
        let ende = Date().addingTimeInterval(10)
        while (s.value as? String) != soll, Date() < ende { Thread.sleep(forTimeInterval: 0.2) }
        XCTAssertEqual(s.value as? String, soll)
    }

    /// Screenshot as attachment and, with CHAT_BILDER, as PNG for the layout review.
    private func bild(_ name: String) {
        let s = XCUIScreen.main.screenshot()
        let a = XCTAttachment(screenshot: s)
        a.name = name
        a.lifetime = .keepAlways
        add(a)
        if let ordner = umgebung["CHAT_BILDER"] {
            let geraet = umgebung["SIMULATOR_DEVICE_NAME"] ?? "geraet"
            let url = URL(fileURLWithPath: ordner).appendingPathComponent("\(geraet)-\(name).png")
            try? s.pngRepresentation.write(to: url)
        }
    }
}
