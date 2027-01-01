#if DEBUG
import ChatLogik
import Klient
import SwiftUI

/// UI test of the open chat (`CHAT_CHAT=1`, BA-41): the production chat and group views over a fake
/// core with one member per state (`CHAT_LEER=1`: without messages, one person types;
/// `CHAT_DUNKEL=1`: dark mode, the simulator ignores the appearance set by the test). „tippen“ switches the typing signal, „neu“ delivers a message.
struct Chatprobe: View {
    @State private var app: AppModell
    @State private var klient: Chatklient
    @State private var pfad = NavigationPath([Ziel.chat("runde")])

    init() {
        let a = AppModell(konfiguration: .init(
            server: "http://127.0.0.1:9", onion: nil,
            verzeichnis: FileManager.default.temporaryDirectory.appendingPathComponent("chatprobe")))
        let k = Chatklient()
        a.probe(k)
        _app = State(initialValue: a)
        _klient = State(initialValue: k)
    }

    var body: some View {
        VStack(spacing: 0) {
            NavigationStack(path: $pfad) {
                Text(verbatim: "Anfang").navigationDestination(for: Ziel.self) { ZielAnsicht(ziel: $0, klient: klient) }
            }
            .environment(\.zuZiel) { pfad.append($0) }
            HStack(spacing: Tokens.Abstand.m) {
                Button("tippen") {
                    klient.tippende = klient.tippende.isEmpty ? Chatklient.leer ? ["jonas"] : ["jonas", "mia"] : []
                    app.probeTippen("runde")
                }
                .accessibilityIdentifier("probe-tippen")
                Button("neu") {
                    // As in the core: the message ends the typing of its sender.
                    if !klient.tippende.isEmpty {
                        klient.tippende = []
                        app.probeTippen("runde")
                    }
                    klient.ankommen()
                    app.probeChat("runde")
                }
                .accessibilityIdentifier("probe-neu")
            }
            .padding(Tokens.Abstand.s)
        }
        .environment(app)
        .preferredColorScheme(Chatklient.dunkel ? .dark : .light)
    }
}

private final class Chatklient: Klient, @unchecked Sendable {
    static let dunkel = ProcessInfo.processInfo.environment["CHAT_DUNKEL"] == "1"
    static let leer = ProcessInfo.processInfo.environment["CHAT_LEER"] == "1"
    var tippende: [String] = []
    private var verlauf: [NachrichtAnsicht]
    private var mitglieder: [MitgliedAnsicht]

    init() {
        mitglieder = [
            Chatklient.mitglied("ich", .selbst), Chatklient.mitglied("neu", .keiner), Chatklient.mitglied("offen", .angefragt(chat: "offen")),
            Chatklient.mitglied("fragt", .fragtAn(anfrage: "fragt")), Chatklient.mitglied("kontakt", .kontakt(chat: "kontakt")),
            Chatklient.mitglied("blockiert", .blockiert), Chatklient.mitglied("doppelt", .namensgleich),
        ]
        verlauf = (1...30).map { Chatklient.nachricht("n\($0)", "Nachricht Nummer \($0)", von: "kontakt") }
        verlauf += [
            Chatklient.nachricht("s1", "ben hat kim, mia und noch-ein-langer-benutzername hinzugefügt", art: .gruppe),
            Chatklient.nachricht("s2", "mia hat einen Screenshot gemacht", art: .bildschirmfoto),
            Chatklient.nachricht("d", "Von doppelt", von: "doppelt"),
            Chatklient.nachricht("b", "Hi", von: "blockiert"),
            Chatklient.nachricht("k", "Von kontakt", von: "kontakt"),
            Chatklient.nachricht("f", "Von fragt", von: "fragt"),
            Chatklient.nachricht("o", "Von offen", von: "offen"),
            Chatklient.nachricht("m", "Hallo zusammen", von: "neu"),
        ]
        if Self.leer { verlauf = [] }
        super.init(noHandle: NoHandle())
    }

    required init(unsafeFromHandle handle: UInt64) { fatalError("not used") }

    func ankommen() { verlauf.append(Self.nachricht("a\(verlauf.count)", "Da ist sie", von: "kontakt")) }

    private static func mitglied(_ name: String, _ stand: Mitgliedsstand) -> MitgliedAnsicht {
        MitgliedAnsicht(name: name, identitaet: name, admin: name == "ich", eigen: name == "ich", marke: "Gruppenmitglied",
                        zustand: .unverifiziert, warnung: nil, stand: stand, geraete: 1)
    }

    private static func nachricht(_ id: String, _ text: String, von: String? = nil, art: Systemart? = nil) -> NachrichtAnsicht {
        NachrichtAnsicht(id: id, eigen: false, text: text, zeitMs: 1_766_400_000_000, zustand: nil, sendestatus: nil,
                         absender: von, absenderIdentitaet: von, absenderMarke: von == nil ? "" : "Gruppenmitglied",
                         absenderWarnung: nil, datei: nil, einmal: false, geoeffnet: false, geoeffnetVon: [],
                         unbekannt: false, loeschtInMs: 0, system: art != nil, systemart: art)
    }

    private func gesetzt(_ identitaet: String, _ stand: Mitgliedsstand) -> KontaktAnsicht {
        mitglieder = mitglieder.map { $0.identitaet == identitaet ? Self.mitglied($0.name, stand) : $0 }
        return KontaktAnsicht(name: identitaet, gruppe: identitaet, zustand: .unverifiziert, weg: .name, angelegtMs: 0,
                              pausiert: false, geraete: 1, neuesGeraet: false)
    }

    override func eingerichtet() -> Bool { true }
    override func einstellungen() async throws -> Einstellungen { throw CancellationError() }
    override func chats() async throws -> [Chatzeile] {
        [Chatzeile(gruppe: "runde", titel: "Runde", art: .gruppe, letzte: nil, ungelesen: 0, aktivitaetMs: 1,
                   pausiert: false, beendet: false, gestoert: false, ohneBildschirmschutz: [])]
    }
    override func nachrichten(gruppe: String) async throws -> [NachrichtAnsicht] { gruppe == "runde" ? verlauf : [] }
    override func chatRegel(gruppe: String) async throws -> Regel { Regel(nachAnsehen: 86_400_000, ungesehen: 345_600_000) }
    override func gruppe(gruppe: String) async throws -> GruppeAnsicht {
        GruppeAnsicht(gruppe: gruppe, name: "Runde", admin: true, mitglieder: mitglieder, verlassen: false, angelegtMs: 0)
    }
    override func mitgliedGeraetestufe(name: String, identitaet: String) async throws -> Geraetestufe { throw CancellationError() }
    override func ansehen(gruppe: String) async throws {}
    override func abholen(gruppe: String) async throws {}
    override func tippen(gruppe: String, tippt: Bool) async throws {}
    override func tipptGerade(gruppe: String) -> [String] { tippende }
    override func stummeChats() async throws -> [String] { [] }
    override func kontakte() async throws -> [KontaktAnsicht] { [] }
    override func quittungen() async throws -> Bool { true }
    override func chatQuittungen(gruppe: String) async throws -> Quittungseinstellung {
        Quittungseinstellung(an: true, eigeneWahl: nil, partnerAus: false)
    }
    override func mitgliedAnfragen(gruppe: String, identitaet: String) async throws -> KontaktAnsicht {
        gesetzt(identitaet, .angefragt(chat: identitaet))
    }
    override func anfrageAnnehmen(gruppe: String) async throws -> KontaktAnsicht { gesetzt(gruppe, .kontakt(chat: gruppe)) }
}
#endif
