import ChatLogik
import Klient
import SwiftUI
import UserNotifications

@main
struct SichererChatApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    @State private var app = AppModell(konfiguration: Start.konfiguration())
    @State private var geraet = Geraeteeinstellungen(verdacht: !Start.uiTest && Geraetepruefung.verdacht)
    @Environment(\.scenePhase) private var szene

    var body: some Scene {
        WindowGroup {
            inhalt
                .bildschutz()
                .overlay(alignment: .topLeading) {
                    if Start.testMitteilung, app.getipptGeladen != nil {
                        Text(verbatim: "·").font(.system(size: 4)).accessibilityIdentifier("getippt-geladen")
                    }
                }
                .environment(app)
                .environment(geraet)
                .onOpenURL { app.linkErhalten($0.absoluteString) }
                .onAppear {
                    delegate.verbinden(app)
                    // BA-31: voice recordings left behind by a killed app.
                    Sprachaufnahme.resteEntfernen()
                    app.starten()
                    Start.testMitteilungErlauben()
                }
        }
        .onChange(of: szene) { _, neu in
            switch neu {
            case .background:
                Start.testMitteilungPlanen()
                Ausgangsdienst.hintergrund(app)
            case .active:
                Ausgangsdienst.entfernen()
                Task { await app.vordergrund() }
            default: break
            }
        }
    }

    @ViewBuilder private var inhalt: some View {
        #if DEBUG
        if Start.testPuls { Pulsprobe() } else if Start.testListe { Listenprobe() } else if Start.testChat { Chatprobe() } else { Wurzel() }
        #else
        Wurzel()
        #endif
    }
}

/// Start configuration. UI tests (DEBUG only) pass `CHAT_SERVER` (local test server, no Tor,
/// no App Attest) and `CHAT_ZURUECKSETZEN=1` (fresh data directory).
enum Start {
    static func konfiguration() -> AppModell.Konfiguration {
        let basis = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        let ordner = basis.appendingPathComponent("chat", isDirectory: true)
        #if DEBUG
        let umgebung = ProcessInfo.processInfo.environment
        if umgebung["CHAT_ZURUECKSETZEN"] == "1" { try? FileManager.default.removeItem(at: ordner) }
        if let server = umgebung["CHAT_SERVER"] {
            return .init(server: server, onion: nil, verzeichnis: ordner, plattform: Geraeteschluessel(),
                         passkeys: Passkeydienst(), attestierung: nil, linkspeicher: Linkablage())
        }
        #endif
        return .produktion(verzeichnis: ordner, plattform: Geraeteschluessel(), passkeys: Passkeydienst(),
                           attestierung: Attestierungsdienst(), linkspeicher: Linkablage())
    }

    /// Screen protection (AE-16): always on; UI tests switch it on with `CHAT_BILDSCHUTZ=1` only, so
    /// the layout and App Store screenshots keep their content.
    static var bildschutz: Bool {
        !uiTest || ["1", "sichtbar"].contains(ProcessInfo.processInfo.environment["CHAT_BILDSCHUTZ"] ?? "")
    }

    /// UI tests only: protection layers in place but not blanked (layout check, AU-10).
    static var bildschutzSichtbar: Bool {
        uiTest && ProcessInfo.processInfo.environment["CHAT_BILDSCHUTZ"] == "sichtbar"
    }

    static var uiTest: Bool {
        #if DEBUG
        return ProcessInfo.processInfo.environment["CHAT_SERVER"] != nil
        #else
        return false
        #endif
    }

    /// UI test of the notification tap (BA-34/T10, `CHAT_MITTEILUNG=1`, DEBUG only): the simulator
    /// gets no push, so the app posts the same text locally when it goes to the background.
    static var testMitteilung: Bool {
        uiTest && ProcessInfo.processInfo.environment["CHAT_MITTEILUNG"] == "1"
    }

    /// UI test of „Bewegung reduzieren“ (`CHAT_PULS=1`, DEBUG only): shows `Pulsprobe`, which pulses
    /// as in normal use.
    static var testPuls: Bool {
        uiTest && ProcessInfo.processInfo.environment["CHAT_PULS"] == "1"
    }

    /// UI test of the chat list during a fetch (`CHAT_LISTE=1`, DEBUG only): shows `Listenprobe`.
    static var testListe: Bool {
        uiTest && ProcessInfo.processInfo.environment["CHAT_LISTE"] == "1"
    }

    /// UI test of the open group chat (`CHAT_CHAT=1`, DEBUG only): shows `Chatprobe`.
    static var testChat: Bool {
        uiTest && ProcessInfo.processInfo.environment["CHAT_CHAT"] == "1"
    }

    /// UI test of the moving dots (`CHAT_PUNKTE=1`, DEBUG only): the bubble moves as in normal use.
    static var testPunkte: Bool {
        uiTest && ProcessInfo.processInfo.environment["CHAT_PUNKTE"] == "1"
    }

    /// UI test of the retry at the end of the history (`CHAT_VERFEHLT=1`, DEBUG only): the first move
    /// is left out as if it had missed, and the retry keeps checking for longer.
    static var testVerfehlt: Bool {
        uiTest && ProcessInfo.processInfo.environment["CHAT_VERFEHLT"] == "1"
    }

    static func testMitteilungErlauben() {
        guard testMitteilung else { return }
        UNUserNotificationCenter.current().requestAuthorization(options: [.alert]) { _, _ in }
    }

    static func testMitteilungPlanen() {
        guard testMitteilung else { return }
        let inhalt = UNMutableNotificationContent()
        inhalt.body = "Neue Nachricht"
        UNUserNotificationCenter.current().add(UNNotificationRequest(
            identifier: "test", content: inhalt, trigger: UNTimeIntervalNotificationTrigger(timeInterval: 2, repeats: false)))
    }
}

/// Notification permission; the APNs token arrives in AppDelegate (BA-23/T05).
enum Mitteilungen {
    static func anfragen() async -> Bool {
        if Start.uiTest { return false }
        let erlaubt = (try? await UNUserNotificationCenter.current()
            .requestAuthorization(options: [.alert, .sound])) ?? false
        if erlaubt { await MainActor.run { UIApplication.shared.registerForRemoteNotifications() } }
        return erlaubt
    }
}
