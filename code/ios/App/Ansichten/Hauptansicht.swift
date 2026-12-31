import ChatLogik
import Klient
import SwiftUI

/// Navigation targets inside the tabs.
enum Ziel: Hashable {
    case chat(String)
    case gruppe(String)
    case neueGruppe
    case mitgliederHinzufuegen(String)
    case kontakt(String)
    case kontaktQr
    case kontaktName
    /// Code filled in from an invite link (FE-15), else empty.
    case kontaktCode(String)
    case anfragen
    case geraete
    case entsperren
    case sicherheit
    case notfall
    case melden(String)
    case verbindungsprobleme
    case benachrichtigungen
}

private struct ZuZielSchluessel: EnvironmentKey {
    static let defaultValue: @MainActor (Ziel) -> Void = { _ in }
}

extension EnvironmentValues {
    /// Opens a target in the current tab from code (e.g. after a sheet closed).
    var zuZiel: @MainActor (Ziel) -> Void {
        get { self[ZuZielSchluessel.self] }
        set { self[ZuZielSchluessel.self] = newValue }
    }
}

/// Unlocked app: Chats, Kontakte, Einstellungen.
struct Hauptansicht: View {
    @Environment(AppModell.self) private var app
    @State private var reiter = 0
    @State private var chatsPfad = NavigationPath()
    @State private var kontaktePfad = NavigationPath()
    @State private var einstellungenPfad = NavigationPath()

    var body: some View {
        if let k = app.klient {
            TabView(selection: $reiter) {
                NavigationStack(path: $chatsPfad) {
                    Group {
                        if let liste = app.chatliste { ChatlisteAnsicht(modell: liste) { reiter = 1 } }
                    }
                    .navigationDestination(for: Ziel.self) { ZielAnsicht(ziel: $0, klient: k) }
                }
                .environment(\.zuZiel) { chatsPfad.append($0) }
                .tabItem { Label("Chats", systemImage: "bubble.left.and.bubble.right") }
                .tag(0)
                NavigationStack(path: $kontaktePfad) {
                    KontakteAnsicht(modell: KontakteModell(klient: k))
                        .navigationDestination(for: Ziel.self) { ZielAnsicht(ziel: $0, klient: k) }
                }
                .environment(\.zuZiel) { kontaktePfad.append($0) }
                .tabItem { Label("Kontakte", systemImage: "person.2") }
                .tag(1)
                NavigationStack(path: $einstellungenPfad) {
                    EinstellungenAnsicht(klient: k)
                        .navigationDestination(for: Ziel.self) { ZielAnsicht(ziel: $0, klient: k) }
                }
                .environment(\.zuZiel) { einstellungenPfad.append($0) }
                .tabItem { Label("Einstellungen", systemImage: "gearshape") }
                .tag(2)
            }
            .tint(Color.akzent)
            .onChange(of: app.links.kontakt, initial: true) { _, _ in
                guard let code = app.links.kontaktNehmen() else { return }
                kontaktePfad = NavigationPath([Ziel.kontaktCode(code)])
                reiter = 1
            }
        }
    }
}

/// Screen for a navigation target.
struct ZielAnsicht: View {
    let ziel: Ziel
    let klient: Klient

    var body: some View {
        switch ziel {
        case let .chat(g): ChatAnsicht(modell: ChatModell(klient: klient, gruppe: g))
        case let .gruppe(g): GruppeInfoAnsicht(modell: GruppeModell(klient: klient, gruppe: g))
        case .neueGruppe: GruppeNeuAnsicht(modell: GruppeWahl(klient: klient))
        case let .mitgliederHinzufuegen(g): MitgliederHinzufuegen(klient: klient, gruppe: g)
        case let .kontakt(g): KontaktDetail(modell: KontakteModell(klient: klient), gruppe: g)
        case .kontaktQr: KontaktQrAnsicht(modell: KontaktHinzufuegen(klient: klient))
        case .kontaktName: KontaktNameAnsicht(modell: KontaktHinzufuegen(klient: klient))
        case let .kontaktCode(c): KontaktCodeAnsicht(modell: KontaktHinzufuegen(klient: klient), eingabe: c).id(c)
        case .anfragen: AnfragenAnsicht(liste: KontakteModell(klient: klient), modell: KontaktHinzufuegen(klient: klient))
        case .geraete: GeraeteAnsicht(modell: GeraeteModell(klient: klient))
        case .entsperren: EntsperrEinstellungen(modell: Entsperrwege(klient: klient))
        case .sicherheit: SicherheitAnsicht()
        case .notfall: NotfallAnsicht(modell: SicherheitsEinstellungen(klient: klient))
        case let .melden(g): MeldenAnsicht(modell: MeldenModell(klient: klient, gruppe: g))
        case .verbindungsprobleme: VerbindungsproblemeAnsicht()
        case .benachrichtigungen: BenachrichtigungenAnsicht()
        }
    }
}

/// Chat overview (port of Chatliste.svelte).
struct ChatlisteAnsicht: View {
    @Environment(AppModell.self) private var app
    /// Owned by the app model, which replaces it on lock: no `@State`, that would keep the old one.
    let modell: Chatliste
    var zuKontakten: () -> Void

    var body: some View {
        List {
            switch modell.anzeige(abruf: app.wirdAbgerufen) {
            case .geruest:
                GeruestChats()
            case .leer:
                VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                    Text("Noch keine Chats").font(.kartentitel)
                    Text("Füge unter „Kontakte“ jemanden hinzu, dann kannst du hier schreiben.").foregroundStyle(Color.leise)
                    Button("Kontakt hinzufügen", action: zuKontakten).buttonStyle(Knopfstil(art: .haupt, breit: false))
                }
                .karte().listRowBackground(Color.clear).listRowSeparator(.hidden)
            case .zeilen:
                ForEach(modell.chats, id: \.gruppe) { c in
                    NavigationLink(value: Ziel.chat(c.gruppe)) {
                        ChatZeileAnsicht(c: c, stumm: modell.stumm.contains(c.gruppe), laedt: app.wirdAbgerufen)
                    }
                    .listRowBackground(Color.hintergrund)
                    // Rows on screen = contacts a screenshot concerns (AE-20).
                    .onAppear { app.sicht.zeileSichtbar(gruppe: c.gruppe, liste: "Chatliste") }
                    .onDisappear { app.sicht.zeileWeg(gruppe: c.gruppe) }
                }
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(Color.hintergrund)
        .accessibilityIdentifier("chatliste")
        .navigationTitle("Chats")
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                NavigationLink("Neue Gruppe", value: Ziel.neueGruppe)
            }
        }
        .refreshable { await modell.aktualisieren() }
        // Overlay, so the rows do not move (FE-10).
        .overlay(alignment: .top) {
            if app.wirdAbgerufen {
                ProgressView()
                    .padding(Tokens.Abstand.s)
                    .background(.regularMaterial, in: Circle())
                    .padding(.top, Tokens.Abstand.s)
                    .allowsHitTesting(false)
                    .accessibilityLabel("Chats werden geladen")
                    .accessibilityIdentifier("chats-laden")
            }
        }
        .task(id: ObjectIdentifier(modell)) { await modell.laden() }
        .onChange(of: app.chatStand) { _, _ in Task { await modell.laden() } }
        .onChange(of: app.kontakteStand) { _, _ in Task { await modell.laden() } }
    }
}

struct ChatZeileAnsicht: View {
    let c: Chatzeile
    var stumm = false
    /// The message line is a pulsing bar until the fetch is done (D-44).
    var laedt = false

    var body: some View {
        HStack(alignment: .top, spacing: Tokens.Abstand.s) {
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(c.titel).font(.body.weight(.semibold)).lineLimit(1)
                    if c.art == .gruppe { Marke(text: "Gruppe") }
                    if stumm {
                        Image(systemName: "bell.slash").font(.footnote).foregroundStyle(Color.leise)
                            .accessibilityLabel("Stummgeschaltet")
                    }
                }
                // Bar and text lie over the same empty line: emoji would make the text itself a little higher.
                Text(verbatim: " ").font(.info).lineLimit(1).frame(maxWidth: .infinity).hidden()
                    .overlay(alignment: .leading) {
                        if laedt {
                            Geruestzeile(breite: 0.7, stil: .info).pulsieren()
                                .accessibilityElement(children: .ignore)
                                .accessibilityLabel("Nachricht wird geladen")
                        } else {
                            Text(Texte.vorschau(c)).font(.info).lineLimit(1)
                                .foregroundStyle(c.ungelesen > 0 ? Color.text : Color.leise)
                                .fontWeight(c.ungelesen > 0 ? .semibold : .regular)
                        }
                    }
            }
            Spacer(minLength: 4)
            // Lower than title and preview together, so a new badge does not make the row higher (BA-37).
            VStack(alignment: .trailing, spacing: 2) {
                if let l = c.letzte { Text(Zeit.liste(ms: l.zeitMs)).font(.footnote).foregroundStyle(Color.leise) }
                if c.gestoert && !c.beendet {
                    Marke(text: "Gestört", ton: .gefahr)
                } else if c.pausiert {
                    Marke(text: "Pausiert")
                } else if c.ungelesen > 0 {
                    Text(c.ungelesen > 99 ? "99+" : "\(c.ungelesen)")
                        .font(.footnote.weight(.bold)).foregroundStyle(Color.knopfText)
                        .padding(.horizontal, 7).padding(.vertical, 1)
                        .background(Color.knopf, in: Capsule())
                        .accessibilityLabel("\(c.ungelesen) ungelesen")
                }
            }
        }
        .padding(.vertical, 4)
        .accessibilityElement(children: .combine)
    }
}
