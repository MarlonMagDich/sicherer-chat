import ChatLogik
import SwiftUI

/// Switches between the screen families of AppModell.Phase.
struct Wurzel: View {
    @Environment(AppModell.self) private var app
    @Environment(Geraeteeinstellungen.self) private var geraet

    var body: some View {
        Group {
            switch app.phase {
            case .start:
                TorStartAnsicht()
            case .willkommen:
                Willkommen()
            case .registrieren:
                if let k = app.klient {
                    RegistrierenAnsicht(modell: Registrierung(klient: k, einladung: app.links.konto?.code ?? "", linkAktuell: { [app] in
                        app.links.pruefen()
                        return app.links.konto?.code
                    }))
                }
            case .koppeln:
                if let k = app.klient { KoppelnAnsicht(klient: k) }
            case .gesperrt:
                if geraet.entsperrenGesperrt {
                    UnsicherGesperrt()
                } else if let k = app.klient {
                    EntsperrenAnsicht(klient: k).id(app.sperrStand)
                }
            case .einfuehrung:
                Einfuehrung()
            case .offen:
                Hauptansicht()
            case let .defekt(text):
                VStack(alignment: .leading, spacing: Tokens.Abstand.m) {
                    Text("mmd. chat lässt sich nicht öffnen").titel()
                    Text(text).foregroundStyle(Color.leise)
                }
                .padding().frame(maxHeight: .infinity).seite()
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) {
            if app.torLaedt && app.phase != .start && !app.wartetAufTor { TorLeiste(status: app.tor!) }
        }
        .sheet(isPresented: Binding(get: { app.torProblemZeigen && app.phase != .start },
                                    set: { if !$0 { app.torProblemSchliessen() } })) {
            VerbindungsproblemeAnsicht(schliessen: { app.torProblemSchliessen() })
        }
        .animation(.default, value: app.phase)
        // Before there is an account, a waiting code can expire while these screens are up (FE-15).
        .task(id: app.phase == .willkommen || app.phase == .registrieren) {
            while !Task.isCancelled, app.phase == .willkommen || app.phase == .registrieren {
                app.links.pruefen()
                try? await Task.sleep(for: .seconds(10))
            }
        }
        .alert("Einladungslink", isPresented: Binding(get: { app.links.hinweis != nil },
                                                      set: { if !$0 { app.links.hinweis = nil } })) {
            Button("Verstanden") { app.links.hinweis = nil }
        } message: {
            Text(app.links.hinweis ?? "")
        }
        .alert(Geraetewarnung.titel, isPresented: Binding(get: { geraet.warnungZeigen && app.phase != .start },
                                                          set: { if !$0 { geraet.warnungBestaetigt = true } })) {
            Button("Verstanden") { geraet.warnungBestaetigt = true }
        } message: {
            Text(Geraetewarnung.befund + " " + Geraetewarnung.grundsatz)
        }
    }
}

/// Unlock refused on a device with signs of a jailbreak (setting „Auf unsicheren Geräten nicht
/// entsperren“, BA-23/T04). Only the local data can be deleted here.
struct UnsicherGesperrt: View {
    @Environment(AppModell.self) private var app
    @State private var fragen = false

    var body: some View {
        Blatt {
            Text(Geraetewarnung.titel).titel().accessibilityIdentifier("unsicher-gesperrt")
            Text(Geraetewarnung.grundsatz).warnkasten()
            Text(Geraetewarnung.gesperrt).foregroundStyle(Color.leise)
            Button("Daten auf diesem Gerät löschen") { fragen = true }.buttonStyle(.gefahr)
        }
        .confirmationDialog("Alle Daten auf diesem Gerät löschen?", isPresented: $fragen, titleVisibility: .visible) {
            Button("Löschen", role: .destructive) { app.lokalLoeschen() }
        } message: {
            Text("Chats und Schlüssel auf diesem iPhone werden gelöscht. Dein Konto bleibt auf deinen anderen Geräten erhalten.")
        }
    }
}

/// Scrolling page with the standard padding.
struct Blatt<Inhalt: View>: View {
    @ViewBuilder let inhalt: () -> Inhalt

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Tokens.Abstand.m) { inhalt() }
                .padding(.horizontal, Tokens.Abstand.m)
                .padding(.vertical, Tokens.Abstand.l)
        }
        .scrollDismissesKeyboard(.interactively)
        .seite()
    }
}

/// Welcome screen of a device without an account.
struct Willkommen: View {
    @Environment(AppModell.self) private var app

    var body: some View {
        Blatt {
            Text("mmd. chat").titel().accessibilityIdentifier("willkommen")
            Text("Ende-zu-Ende- und quantensicher verschlüsselter Chat mit deinen Kontakten.")
                .foregroundStyle(Color.leise)
            if let h = app.hinweis {
                Text(h).warnkasten()
            }
            if app.links.konto != nil {
                Text("Dein Einladungscode ist gemerkt. Tippe auf „Konto erstellen“, er ist dort schon eingetragen.")
            }
            if app.links.kontakt != nil {
                Text("Die Einladung deines Kontakts ist gemerkt. Du kannst sie einlösen, sobald dein Konto eingerichtet ist.")
            }
            Spacer(minLength: Tokens.Abstand.l)
            Button("Konto erstellen") { app.zu(.registrieren) }.buttonStyle(.haupt)
            Button("Mit bestehendem Konto verbinden") { app.zu(.koppeln) }.buttonStyle(.zweit)
            Text("Für ein neues Konto brauchst du einen Einladungscode von jemandem, der den Chat schon nutzt.")
                .font(.info).foregroundStyle(Color.leise)
            // One line if it fits, else two (no hyphenated „Nutzungsbedingun-gen“ on small phones).
            ViewThatFits(in: .horizontal) {
                HStack {
                    Link("Datenschutz", destination: URL(string: Adressen.datenschutz)!)
                    Text("·").foregroundStyle(Color.leise)
                    Link("Impressum", destination: URL(string: Adressen.impressum)!)
                    Text("·").foregroundStyle(Color.leise)
                    Link("Nutzungsbedingungen", destination: URL(string: Adressen.nutzungsbedingungen)!)
                }
                .fixedSize()
                VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                    HStack {
                        Link("Datenschutz", destination: URL(string: Adressen.datenschutz)!)
                        Text("·").foregroundStyle(Color.leise)
                        Link("Impressum", destination: URL(string: Adressen.impressum)!)
                    }
                    Link("Nutzungsbedingungen", destination: URL(string: Adressen.nutzungsbedingungen)!)
                }
            }
            .font(.info)
        }
    }
}
