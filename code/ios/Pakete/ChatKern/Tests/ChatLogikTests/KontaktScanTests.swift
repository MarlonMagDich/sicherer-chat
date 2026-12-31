import Klient
import XCTest
@testable import ChatLogik

private final class ScanKlient: Klient, @unchecked Sendable {
    var codes: [String] = []
    var qrs: [Bool] = []

    init() { super.init(noHandle: NoHandle()) }
    required init(unsafeFromHandle handle: UInt64) { fatalError("not used") }

    private func kontakt(_ z: Kontaktzustand, _ w: Weg) -> KontaktAnsicht {
        KontaktAnsicht(name: "lena", gruppe: "g", zustand: z, weg: w, angelegtMs: 0, pausiert: false, geraete: 1, neuesGeraet: false)
    }
    override func kontaktcodeErstellen() async throws -> String { "eigener-code" }
    override func kontaktcodeEinloesen(code: String) async throws -> KontaktAnsicht {
        codes.append(code)
        return kontakt(.unverifiziert, .code)
    }
    override func kontaktQrScannen(text: String, ausFoto: Bool) async throws -> KontaktAnsicht {
        qrs.append(ausFoto)
        return kontakt(ausFoto ? .unverifiziert : .verifiziert, .qr)
    }
}

/// Scanning invitations and personal QR codes (FE-16); same cases as Android.
final class KontaktScanTests: XCTestCase {
    private let seite = "https://chat.marlonmagdich.de/einladung"
    /// Expires at hour 499584 (2026-12-28).
    private let code = "003s-z000-0000-0000-0000-0000-0000-0000"
    private let ablauf = Date(timeIntervalSince1970: 499_584 * 3600)

    @MainActor func testEinladungWirdEingeloestUndVerifiziertNicht() async {
        let k = ScanKlient(), m = KontaktHinzufuegen(klient: k)
        let ok = await m.gescannt("\(seite)#kontakt=\(code)", ausFoto: false, jetzt: ablauf.addingTimeInterval(-1))
        XCTAssertTrue(ok)
        XCTAssertEqual(k.codes, [code])
        XCTAssertTrue(k.qrs.isEmpty)
        XCTAssertTrue(m.meldung!.contains("verifiziert nicht"))
    }

    @MainActor func testAbgelaufenUndNeuesKontoLoesenNichtsEin() async {
        let k = ScanKlient(), m = KontaktHinzufuegen(klient: k)
        let alt = await m.gescannt("\(seite)#kontakt=\(code)", ausFoto: false, jetzt: ablauf)
        XCTAssertFalse(alt)
        XCTAssertTrue(m.fehler!.contains("abgelaufen"))
        let konto = await m.gescannt("\(seite)#einladung=\(code)", ausFoto: true, jetzt: ablauf.addingTimeInterval(-1))
        XCTAssertFalse(konto)
        XCTAssertTrue(m.fehler!.contains("neues Konto"))
        XCTAssertTrue(k.codes.isEmpty && k.qrs.isEmpty)
    }

    /// The screen shows the result in the card of the last action (`erstellt`).
    @MainActor func testScanNachDemErstellenZeigtSeinErgebnis() async {
        let k = ScanKlient(), m = KontaktHinzufuegen(klient: k)
        let vorher = ablauf.addingTimeInterval(-1)
        for (text, ok) in [("\(seite)#kontakt=\(code)", true), ("\(seite)#einladung=\(code)", false), ("persoenlich", true)] {
            await m.codeErstellen()
            XCTAssertNotNil(m.code)
            XCTAssertTrue(m.erstellt)
            let ergebnis = await m.gescannt(text, ausFoto: false, jetzt: vorher)
            XCTAssertEqual(ergebnis, ok)
            XCTAssertFalse(m.erstellt, text)
            XCTAssertEqual(m.meldung != nil, ok)
            XCTAssertEqual(m.fehler == nil, ok)
        }
    }

    @MainActor func testPersoenlicherQrBehaeltDieQuelle() async {
        let k = ScanKlient(), m = KontaktHinzufuegen(klient: k)
        _ = await m.gescannt("persoenlich", ausFoto: false)
        XCTAssertTrue(m.meldung!.contains("verifizierter Kontakt"))
        _ = await m.gescannt("persoenlich", ausFoto: true)
        XCTAssertTrue(m.meldung!.contains("nicht verifiziert"))
        XCTAssertEqual(k.qrs, [false, true])
        XCTAssertTrue(k.codes.isEmpty)
    }
}
