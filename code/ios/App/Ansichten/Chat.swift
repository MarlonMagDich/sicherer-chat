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
    @State private var foto: PhotosPickerItem?
    @State private var dateiWahl = false
    @State private var fotoWahl = false
    @State private var anhangMenue = false

    var body: some View {
        VStack(spacing: 0) {
            NachrichtenListe(modell: modell)
            ChatEingabe(modell: modell, fotoWahl: $fotoWahl, dateiWahl: $dateiWahl)
        }
        .background(Color.hintergrund)
        .navigationTitle(modell.titel)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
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
        .photosPicker(isPresented: $fotoWahl, selection: $foto, matching: .images)
        .fileImporter(isPresented: $dateiWahl, allowedContentTypes: [.item]) { ergebnis in
            guard case let .success(url) = ergebnis else { return }
            Task { await dateiSenden(url) }
        }
        .onChange(of: foto) { _, neu in
            guard let neu else { return }
            foto = nil
            Task { await bildSenden(neu) }
        }
        .task { await modell.abholen() }
        // A screenshot here concerns this chat only (AE-20).
        .onAppear { app.sicht.chatOffen(gruppe: modell.gruppe, titel: modell.titel, istGruppe: modell.istGruppe) }
        .onChange(of: modell.titel) { _, t in app.sicht.chatOffen(gruppe: modell.gruppe, titel: t, istGruppe: modell.istGruppe) }
        .onDisappear { app.sicht.chatZu(gruppe: modell.gruppe) }
        .ladeAnzeige(modell.istLaden && modell.nachrichten.isEmpty, text: "Nachrichten werden geladen …")
        .onChange(of: app.chatStand) { _, _ in
            if app.zuletztGeaenderterChat == modell.gruppe { Task { await modell.laden() } }
        }
    }

    private func bildSenden(_ item: PhotosPickerItem) async {
        guard let daten = try? await item.loadTransferable(type: Data.self) else { return }
        let typ = item.supportedContentTypes.first?.preferredMIMEType ?? "image/jpeg"
        let endung = item.supportedContentTypes.first?.preferredFilenameExtension ?? "jpg"
        // Re-encode as JPEG (drops metadata such as GPS position).
        let bild = UIImage(data: daten)
        let jpeg = bild?.jpegData(compressionQuality: 0.85)
        await modell.dateiSenden(name: jpeg != nil ? "bild.jpg" : "bild.\(endung)",
                                 typ: jpeg != nil ? "image/jpeg" : typ,
                                 inhalt: jpeg ?? daten, vorschau: bild.flatMap(Vorschaubild.erzeugen))
    }

    private func dateiSenden(_ url: URL) async {
        let zugriff = url.startAccessingSecurityScopedResource()
        defer { if zugriff { url.stopAccessingSecurityScopedResource() } }
        guard let daten = try? Data(contentsOf: url) else { return }
        let typ = UTType(filenameExtension: url.pathExtension)?.preferredMIMEType ?? "application/octet-stream"
        let vorschau = Texte.istBild(typ) ? UIImage(data: daten).flatMap(Vorschaubild.erzeugen) : nil
        await modell.dateiSenden(name: url.lastPathComponent, typ: typ, inhalt: daten, vorschau: vorschau)
    }
}
