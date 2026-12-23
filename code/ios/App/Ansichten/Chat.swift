import ChatLogik
import Klient
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// One chat (port of Chat.svelte) incl. attachments, self-destruct rule and one-time messages.
struct ChatAnsicht: View {
    @Environment(AppModell.self) private var app
    @State var modell: ChatModell
    @State private var regelOffen = false
    @State private var fotos: [PhotosPickerItem] = []
    @State private var dateiWahl = false
    @State private var fotoWahl = false
    @State private var kamera = false
    @State private var anhangMenue = false

    var body: some View {
        VStack(spacing: 0) {
            NachrichtenListe(modell: modell)
            ChatEingabe(modell: modell, fotoWahl: $fotoWahl, dateiWahl: $dateiWahl, kamera: $kamera)
        }
        .background(Color.hintergrund)
        .navigationTitle(modell.titel)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .principal) {
                ChatTitel(titel: modell.titel, tippt: Texte.tippt(app.tippende[modell.gruppe] ?? [], gruppe: modell.istGruppe))
            }
            if modell.istGruppe {
                ToolbarItem(placement: .topBarTrailing) {
                    NavigationLink("Gruppeninfo", value: Ziel.gruppe(modell.gruppe))
                }
            } else {
                ToolbarItem(placement: .topBarTrailing) {
                    NavigationLink(value: Ziel.kontakt(modell.gruppe)) { Image(systemName: "info.circle") }
                        .accessibilityLabel("Kontakt")
                }
            }
        }
        // AE-20: all warnings at the chat top (they no longer scroll away with the messages).
        .safeAreaInset(edge: .top, spacing: 0) {
            VStack(spacing: 0) {
                Button { regelOffen = true } label: {
                    HStack(spacing: 6) {
                        Text(modell.regelKnopf)
                        Image(systemName: "gearshape").accessibilityHidden(true)
                    }
                }
                    .font(.footnote).foregroundStyle(Color.leise)
                    .accessibilityLabel("\(modell.regelKnopf), Einstellung öffnen")
                    .accessibilityIdentifier("regel-oeffnen")
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: .infinity).padding(.vertical, 6).padding(.horizontal, Tokens.Abstand.m)
                WarnBanner(warnungen: modell.warnungen)
                ChatWarnungen(modell: modell)
                    .padding(.horizontal, Tokens.Abstand.m)
            }
            .background(Color.kopf).background(.regularMaterial)
        }
        .sheet(isPresented: $regelOffen) { RegelBogen(modell: modell) }
        .fullScreenCover(isPresented: Binding(get: { modell.offen != nil }, set: { if !$0 { Task { await modell.einmalSchliessen() } } })) {
            if let o = modell.offen { EinmalAnsicht(inhalt: o.inhalt) { Task { await modell.einmalSchliessen() } } }
        }
        // AE-21: several images at once, checked in the preview before sending.
        .photosPicker(isPresented: $fotoWahl, selection: $fotos, maxSelectionCount: maxBildauswahl,
                      selectionBehavior: .ordered, matching: .images)
        .fileImporter(isPresented: $dateiWahl, allowedContentTypes: [.item]) { ergebnis in
            guard case let .success(url) = ergebnis, let a = Anhangaufbereitung.datei(url) else { return }
            modell.vorschauOeffnen([a])
        }
        .onChange(of: fotos) { _, neu in
            guard !neu.isEmpty else { return }
            fotos = []
            Task { modell.vorschauOeffnen(await Anhangaufbereitung.fotos(neu)) }
        }
        // AE-21: camera photo → preview (in memory only, never saved to the photo library).
        .fullScreenCover(isPresented: $kamera) {
            KameraAufnahme { bild in
                kamera = false
                if let bild, let a = Anhangaufbereitung.bild(bild) { modell.vorschauOeffnen([a]) }
            }
            .ignoresSafeArea()
        }
        .sheet(isPresented: Binding(get: { modell.auswahl != nil }, set: { if !$0 { modell.auswahlVerwerfen() } })) {
            AnhangVorschau(modell: modell)
        }
        .task { await modell.abholen() }
        // A screenshot here concerns this chat only (AE-20).
        .onAppear { app.sicht.chatOffen(gruppe: modell.gruppe, titel: modell.titel, istGruppe: modell.istGruppe) }
        .onChange(of: modell.titel) { _, t in app.sicht.chatOffen(gruppe: modell.gruppe, titel: t, istGruppe: modell.istGruppe) }
        .onDisappear { app.sicht.chatZu(gruppe: modell.gruppe) }
        .onChange(of: app.chatStaende[modell.gruppe]) { _, _ in Task { await modell.laden() } }
    }
}
