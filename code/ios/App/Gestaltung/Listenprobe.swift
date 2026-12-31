#if DEBUG
import ChatLogik
import Klient
import SwiftUI
import UIKit

/// UI test of the chat list during a fetch (`CHAT_LISTE=1`, BA-37): the production `ChatlisteAnsicht`
/// over a fake core whose fetches wait for „frei“; „voll“ starts a full fetch as a notification tap does.
struct Listenprobe: View {
    // Both as state: SwiftUI may build this view again, they belong together.
    @State private var app: AppModell
    @State private var ablauf: Listenablauf

    init() {
        let a = AppModell(konfiguration: .init(
            server: "http://127.0.0.1:9", onion: nil,
            verzeichnis: FileManager.default.temporaryDirectory.appendingPathComponent("listenprobe")))
        let s = Listenablauf()
        a.probe(Listenklient(s))
        _app = State(initialValue: a)
        _ablauf = State(initialValue: s)
    }

    var body: some View {
        NavigationStack {
            if let l = app.chatliste { ChatlisteAnsicht(modell: l) {} }
        }
        .safeAreaInset(edge: .bottom) {
            HStack(spacing: Tokens.Abstand.m) {
                Button("voll") { Task { await app.mitteilungGetippt() } }.accessibilityIdentifier("probe-voll")
                Button("frei") { ablauf.frei = true }.accessibilityIdentifier("probe-frei")
                // Tap: reads the state of the system's refresh control now.
                Button(ablauf.ziehen) { ablauf.ziehenLesen() }.accessibilityIdentifier("probe-ziehen")
                Text(verbatim: "\(ablauf.wartet ? "wartet" : "ruht") \(ablauf.abrufe)").accessibilityIdentifier("probe-stand")
            }
            .padding(Tokens.Abstand.s)
        }
        .environment(app)
        .task { await app.entsperrt() }
    }
}

@MainActor
@Observable
private final class Listenablauf {
    var frei = false
    private(set) var wartet = false
    private(set) var abrufe = 0
    private(set) var chats: [Chatzeile] = []
    private(set) var ziehen = "ungelesen"

    /// „aktiv x y w h“ (screen points) while a refresh control spins and is on screen, else „aus“.
    func ziehenLesen() {
        let fenster = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap { $0.windows }
        let rahmen = fenster.lazy.compactMap { self.drehend($0, in: $0) }.first
        ziehen = rahmen.map { "aktiv \(Int($0.minX)) \(Int($0.minY)) \(Int($0.width)) \(Int($0.height))" } ?? "aus"
    }

    private func drehend(_ v: UIView, in fenster: UIWindow) -> CGRect? {
        if v.isHidden || v.alpha < 0.1 { return nil }
        if let r = v as? UIRefreshControl {
            let sichtbar = r.convert(r.bounds, to: fenster).intersection(fenster.bounds)
            return r.isRefreshing && !sichtbar.isNull && sichtbar.width >= 10 && sichtbar.height >= 10 ? sichtbar : nil
        }
        return v.subviews.lazy.compactMap { self.drehend($0, in: fenster) }.first
    }

    /// One fetch: held until released, then every chat has a new text. Cancelled: ends without one.
    func abruf() async throws {
        abrufe += 1
        wartet = true
        defer {
            frei = false
            wartet = false
        }
        while !frei { try await Task.sleep(for: .milliseconds(20)) }
        chats = ["anna", "ben 🎉", "mia"].enumerated().map { i, titel in
            Chatzeile(gruppe: titel, titel: titel, art: .kontakt, letzte: nachricht("Stand \(abrufe) 👋🏽"),
                      ungelesen: i == 1 ? UInt32(abrufe - 1) : 0, aktivitaetMs: UInt64(10 - i),
                      pausiert: false, beendet: false, gestoert: false, ohneBildschirmschutz: [])
        }
    }

    /// Like the core's state lock: a read waits for a running fetch.
    func lesen() async throws -> [Chatzeile] {
        while wartet { try await Task.sleep(for: .milliseconds(20)) }
        return chats
    }

    private func nachricht(_ text: String) -> NachrichtAnsicht {
        NachrichtAnsicht(id: "probe", eigen: false, text: text, zeitMs: 1, zustand: nil, sendestatus: nil,
                         absender: nil, absenderIdentitaet: nil, absenderMarke: "", absenderWarnung: nil, datei: nil, einmal: false,
                         geoeffnet: false, geoeffnetVon: [], unbekannt: false, loeschtInMs: 0, system: false, systemart: nil)
    }
}

private final class Listenklient: Klient, @unchecked Sendable {
    private let ablauf: Listenablauf

    init(_ ablauf: Listenablauf) {
        self.ablauf = ablauf
        super.init(noHandle: NoHandle())
    }

    required init(unsafeFromHandle handle: UInt64) { fatalError("not used") }

    override func eingerichtet() -> Bool { true }
    override func einstellungen() async throws -> Einstellungen { throw CancellationError() }
    override func synchronisieren() async throws { try await ablauf.abruf() }
    override func chats() async throws -> [Chatzeile] { try await ablauf.lesen() }
    override func stummeChats() async throws -> [String] { _ = try await ablauf.lesen(); return [] }
}
#endif
