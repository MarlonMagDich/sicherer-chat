import ChatLogik
import SwiftUI
import UIKit
import UserNotifications

/// Notification settings of this device (BA-30, AE-21): on/off, system permission and sound.
/// Notifications never carry sender or content (D-22), only „Neue Nachricht“.
struct BenachrichtigungenAnsicht: View {
    @Environment(AppModell.self) private var app
    @Environment(\.scenePhase) private var szene
    @State private var erlaubnis: UNAuthorizationStatus?
    @State private var laeuft = false
    @State private var fehler: String?

    var body: some View {
        let b = app.benachrichtigungen
        Blatt {
            Text(Benachrichtigungstexte.erklaerung).font(.info).foregroundStyle(Color.leise)

            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                Toggle(Benachrichtigungstexte.titel, isOn: Binding(get: { b.an }, set: { neu in Task { await umschalten(neu) } }))
                    .font(.kartentitel).disabled(laeuft)
                    .accessibilityIdentifier("benachrichtigungen-an")
                if erlaubnis == .denied {
                    Text(Benachrichtigungstexte.verweigert).font(.info).foregroundStyle(Color.gefahr)
                        .accessibilityIdentifier("mitteilungen-verweigert")
                    if let u = URL(string: UIApplication.openNotificationSettingsURLString) {
                        Link(Benachrichtigungstexte.einstellungenOeffnen, destination: u).buttonStyle(.zweit)
                            .accessibilityIdentifier("iphone-einstellungen")
                    }
                }
            }
            .karte()

            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                Text(Benachrichtigungstexte.ton).font(.kartentitel)
                VStack(spacing: 0) {
                    ForEach(Benachrichtigungston.allCases) { t in
                        tonZeile(t, gewaehlt: b.ton == t)
                        if t != Benachrichtigungston.allCases.last { Divider().overlay(Color.rand) }
                    }
                }
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("benachrichtigungston")
                Text(Benachrichtigungstexte.vibration).font(.info).foregroundStyle(Color.leise)
            }
            .karte()
            .disabled(!b.an || laeuft)
            .opacity(b.an ? 1 : 0.5)

            Fehlerzeile(text: fehler)
        }
        .navigationTitle(Benachrichtigungstexte.titel)
        .navigationBarTitleDisplayMode(.inline)
        .task { await statusLaden() }
        .onChange(of: szene) { _, neu in
            // Back from the iPhone settings: the permission may have changed.
            if neu == .active { Task { await statusLaden() } }
        }
    }

    private func tonZeile(_ t: Benachrichtigungston, gewaehlt: Bool) -> some View {
        Button {
            Task {
                laeuft = true
                fehler = await app.benachrichtigungstonSetzen(t)
                laeuft = false
            }
        } label: {
            HStack {
                Text(t.titel).foregroundStyle(Color.text)
                Spacer()
                if gewaehlt { Image(systemName: "checkmark").foregroundStyle(Color.akzent) }
            }
            .padding(.vertical, Tokens.Abstand.s)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(gewaehlt ? .isSelected : [])
        .accessibilityIdentifier("ton-\(t.rawValue)")
    }

    private func statusLaden() async {
        erlaubnis = await UNUserNotificationCenter.current().notificationSettings().authorizationStatus
    }

    /// On: ask for the permission if iOS never asked, then fetch the APNs token (it reaches the
    /// server via AppDelegate → `pushTokenErhalten`). Off: the server forgets this device.
    private func umschalten(_ an: Bool) async {
        laeuft = true
        defer { laeuft = false }
        if an {
            await statusLaden()
            switch erlaubnis {
            case .notDetermined?:
                _ = await Mitteilungen.anfragen()
                await statusLaden()
            case .authorized?, .provisional?, .ephemeral?:
                if !Start.uiTest { UIApplication.shared.registerForRemoteNotifications() }
            default:
                break
            }
        }
        fehler = await app.benachrichtigungenSetzen(an: an)
    }
}

/// „Stummschalten“ card in the contact and group info (BA-30): no notifications for this chat on
/// any own device.
struct StummKarte: View {
    @State var modell: Stummschaltung
    let text: String

    var body: some View {
        VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
            Toggle(isOn: Binding(get: { modell.stumm }, set: { neu in Task { await modell.setzen(neu) } })) {
                Label(Benachrichtigungstexte.stumm, systemImage: "bell.slash")
            }
            .font(.kartentitel)
            .disabled(!modell.geladen || modell.laeuft)
            .accessibilityIdentifier("stummschalten")
            Text(text).font(.info).foregroundStyle(Color.leise)
            Fehlerzeile(text: modell.fehler)
        }
        .karte()
        .task { await modell.laden() }
    }
}

/// „Lesebestätigungen“ card in the contact and group info (AE-23): this chat's own choice or the
/// global switch.
struct QuittungKarte: View {
    @Environment(AppModell.self) private var app
    @State var modell: Chatquittungen
    let text: String

    var body: some View {
        VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
            Label(Quittungstexte.titel, systemImage: "checkmark.message").font(.kartentitel)
            if let e = modell.einstellung {
                Picker(Quittungstexte.titel, selection: Binding(get: { e.eigeneWahl },
                                                                set: { w in Task { await modell.setzen(w) } })) {
                    ForEach(Quittungstexte.wahl(standard: modell.standard), id: \.1) { Text($0.1).tag($0.0) }
                }
                .pickerStyle(.menu)
                .disabled(modell.laeuft)
                .accessibilityIdentifier("chat-lesebestaetigungen")
                if e.partnerAus { Text(Quittungstexte.partnerAus).font(.info).accessibilityIdentifier("partner-aus") }
            } else if modell.fehler == nil {
                Geruest(art: .zeilen, anzahl: 1)
            }
            Text(text).font(.info).foregroundStyle(Color.leise)
            Fehlerzeile(text: modell.fehler)
        }
        .karte()
        // The contact switching theirs off arrives as a chat change.
        .task(id: app.chatStaende[modell.gruppe]) { await modell.laden() }
    }
}
