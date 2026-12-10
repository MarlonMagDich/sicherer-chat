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
    @FocusState private var eingabe: Bool

    var body: some View {
        VStack(spacing: 0) {
            ScrollViewReader { leser in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                        banner
                        if modell.nachrichten.isEmpty {
                            Text("Noch keine Nachrichten. Schreib die erste.").foregroundStyle(Color.leise)
                                .frame(maxWidth: .infinity).padding(.top, Tokens.Abstand.xl)
                        }
                        ForEach(Array(modell.nachrichten.enumerated()), id: \.element.id) { i, n in
                            if i == 0 || Zeit.trenner(ms: modell.nachrichten[i - 1].zeitMs) != Zeit.trenner(ms: n.zeitMs) {
                                Text(Zeit.trenner(ms: n.zeitMs)).font(.footnote.weight(.semibold))
                                    .foregroundStyle(Color.leise).frame(maxWidth: .infinity)
                                    .padding(.vertical, Tokens.Abstand.xs)
                            }
                            Blase(n: n, gruppe: modell.istGruppe, modell: modell).id(n.id)
                        }
                    }
                    .padding(Tokens.Abstand.m)
                    .accessibilityIdentifier("nachrichten")
                }
                .scrollDismissesKeyboard(.interactively)
                .onChange(of: modell.nachrichten.last?.id) { _, id in
                    if let id { withAnimation { leser.scrollTo(id, anchor: .bottom) } }
                }
            }
            eingabeLeiste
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
        .safeAreaInset(edge: .top) {
            Button(modell.regelKnopf) { regelOffen = true }
                .font(.footnote).foregroundStyle(Color.leise)
                .frame(maxWidth: .infinity).padding(.vertical, 6)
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
        .ladeAnzeige(modell.istLaden && modell.nachrichten.isEmpty, text: "Nachrichten werden geladen …")
        .onChange(of: app.chatStand) { _, _ in
            if app.zuletztGeaenderterChat == modell.gruppe { Task { await modell.laden() } }
        }
    }

    @ViewBuilder private var banner: some View {
        if modell.schluesselGeaendert {
            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                Text("Schlüssel geändert").font(.kartentitel)
                Text("Die Schlüssel von \(modell.titel) haben sich geändert. Der Chat ist pausiert, bis du die Änderung bestätigst. Vergleiche danach am besten die Sicherheitsnummer erneut.")
                Button("Bestätigen") { Task { await modell.schluesselBestaetigen() } }.buttonStyle(.haupt)
            }
            .warnkasten()
        }
        if let k = modell.kontakt, k.neuesGeraet {
            NeuesGeraetHinweis(name: k.name, gruppe: k.gruppe)
        }
        if modell.gestoert {
            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                Text(modell.istGruppe ? "Gruppe gestört" : "Chat gestört").font(.kartentitel)
                Text(modell.istGruppe
                     ? "Diese Gruppe ist gestört: Ein Mitglied hat einen ungültigen Schlüsselwechsel gesendet. Lege eine neue Gruppe ohne dieses Mitglied an."
                     : "Dieser Chat ist gestört: Ein Gerät in diesem Chat hat einen ungültigen Schlüsselwechsel gesendet. Lösche den Kontakt und füge ihn neu hinzu, wenn du ihm weiter vertraust.")
            }
            .warnkasten()
        }
    }

    @ViewBuilder private var eingabeLeiste: some View {
        VStack(alignment: .leading, spacing: 6) {
            Fehlerzeile(text: modell.fehler)
            if modell.beendet {
                Text(modell.istGruppe
                     ? "Du bist nicht mehr Mitglied dieser Gruppe. Es können keine Nachrichten mehr gesendet werden."
                     : "Dieser Chat wurde beendet. Es können keine Nachrichten mehr gesendet werden.")
                    .font(.info).foregroundStyle(Color.leise)
            } else {
                if modell.einmal {
                    EinmalSendeHinweis()
                }
                HStack(alignment: .bottom, spacing: Tokens.Abstand.s) {
                    Menu {
                        Button("Bild") { fotoWahl = true }
                        Button("Datei") { dateiWahl = true }
                    } label: {
                        Group {
                            if modell.sendet { ProgressView() } else { Image(systemName: "paperclip") }
                        }
                        .frame(width: Tokens.tippflaeche, height: Tokens.tippflaeche)
                    }
                    .accessibilityLabel("Bild oder Datei senden")
                    .disabled(modell.pausiert || modell.sendet)
                    Button {
                        modell.einmal.toggle()
                    } label: {
                        Image(systemName: modell.einmal ? "1.circle.fill" : "1.circle")
                            .frame(width: Tokens.tippflaeche, height: Tokens.tippflaeche)
                    }
                    .accessibilityLabel(modell.einmal ? "Einmal-Nachricht an" : "Als Einmal-Nachricht senden")
                    .accessibilityIdentifier("einmal")
                    .disabled(modell.pausiert)
                    TextField(modell.platzhalter, text: $modell.entwurf, axis: .vertical)
                        .lineLimit(1...6)
                        .focused($eingabe)
                        .padding(.horizontal, Tokens.feldPolsterWaagrecht).padding(.vertical, 10)
                        .background(Color.flaeche, in: RoundedRectangle(cornerRadius: Tokens.radius))
                        .overlay(RoundedRectangle(cornerRadius: Tokens.radius).stroke(Color.feldRand))
                        .disabled(modell.pausiert)
                        .accessibilityLabel("Nachricht")
                        .accessibilityIdentifier("eingabe")
                    // Icon instead of a text button: on the iPhone SE the field otherwise gets
                    // so narrow that „Nachricht schreiben“ is cut off.
                    Button { Task { await modell.senden() } } label: {
                        Group {
                            if modell.sendet {
                                ProgressView()
                            } else {
                                Image(systemName: "arrow.up.circle.fill").font(.title)
                            }
                        }
                        .frame(width: Tokens.tippflaeche, height: Tokens.tippflaeche)
                    }
                    .foregroundStyle(modell.sendenMoeglich ? Color.akzent : Color.leise)
                    .disabled(!modell.sendenMoeglich)
                    .accessibilityLabel(modell.sendet ? "Wird gesendet" : "Senden")
                    .accessibilityIdentifier("senden")
                }
            }
        }
        .padding(.horizontal, Tokens.Abstand.m).padding(.vertical, Tokens.Abstand.s)
        .background(Color.kopf).background(.regularMaterial)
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

/// Plain text with tappable web links (no Markdown interpretation).
enum Verlinkt {
    static func text(_ s: String) -> AttributedString {
        var a = AttributedString(s)
        guard let erkenner = try? NSDataDetector(types: NSTextCheckingResult.CheckingType.link.rawValue) else { return a }
        for t in erkenner.matches(in: s, range: NSRange(s.startIndex..., in: s)) {
            guard let url = t.url, ["http", "https"].contains(url.scheme?.lowercased() ?? ""),
                  let r = Range(t.range, in: s), let ar = Range(r, in: a) else { continue }
            a[ar].link = url
            a[ar].underlineStyle = .single
        }
        return a
    }
}

/// Small blurred-ready thumbnail as data URL (≤ 12 000 characters).
enum Vorschaubild {
    static func erzeugen(_ bild: UIImage) -> String? {
        var kante: CGFloat = 48
        while kante >= 16 {
            let massstab = kante / max(bild.size.width, bild.size.height)
            let groesse = CGSize(width: max(1, bild.size.width * massstab), height: max(1, bild.size.height * massstab))
            let klein = UIGraphicsImageRenderer(size: groesse).image { _ in bild.draw(in: CGRect(origin: .zero, size: groesse)) }
            if let d = klein.jpegData(compressionQuality: 0.5) {
                let url = "data:image/jpeg;base64," + d.base64EncodedString()
                if url.count <= 12_000 { return url }
            }
            kante /= 2
        }
        return nil
    }

    static func bild(_ dataUrl: String?) -> UIImage? {
        guard let u = dataUrl, let komma = u.firstIndex(of: ","),
              let d = Data(base64Encoded: String(u[u.index(after: komma)...])) else { return nil }
        return UIImage(data: d)
    }
}

/// Message bubble.
struct Blase: View {
    let n: NachrichtAnsicht
    let gruppe: Bool
    let modell: ChatModell

    var body: some View {
        VStack(alignment: n.eigen ? .trailing : .leading, spacing: 4) {
            if gruppe && !n.eigen {
                HStack(spacing: 6) {
                    Text(n.absender ?? "Unbekannt").font(.footnote.weight(.semibold))
                    if !n.absenderMarke.isEmpty { Marke(text: n.absenderMarke) }
                    if let w = n.absenderWarnung { Marke(text: w, ton: .gefahr) }
                }
            }
            VStack(alignment: .leading, spacing: 6) {
                if n.einmal {
                    EinmalBlase(n: n) { Task { await modell.einmalOeffnen(n) } }
                } else if n.unbekannt {
                    Text("Diese Nachricht stammt aus einer neueren App-Version. Bitte aktualisiere Sicherer Chat.")
                        .italic()
                } else {
                    if let d = n.datei { Anhang(n: n, d: d, modell: modell) }
                    if !n.text.isEmpty {
                        Text(Verlinkt.text(n.text))
                            .textSelection(.enabled)
                    }
                }
            }
            .padding(.horizontal, 12).padding(.vertical, 8)
            .foregroundStyle(n.eigen ? Color.knopfText : Color.text)
            .background(n.eigen ? Color.knopf : Color.flaeche, in: RoundedRectangle(cornerRadius: Tokens.radiusKarte))
            .overlay(RoundedRectangle(cornerRadius: Tokens.radiusKarte).stroke(n.eigen ? Color.clear : Color.rand))
            Text(meta).font(.caption).foregroundStyle(Color.leise)
        }
        .frame(maxWidth: .infinity, alignment: n.eigen ? .trailing : .leading)
        .padding(n.eigen ? .leading : .trailing, 40)
        .accessibilityElement(children: .contain)
    }

    private var meta: String {
        var teile = [Zeit.uhr(ms: n.zeitMs)]
        if n.eigen, let z = n.zustand { teile.append(Texte.zustellung(z)) }
        if n.loeschtInMs > 0 { teile.append(restText(ms: n.loeschtInMs)) }
        return teile.joined(separator: " · ")
    }
}

/// Image/file inside a bubble (port of teile/Anhang.svelte).
struct Anhang: View {
    let n: NachrichtAnsicht
    let d: DateiAnsicht
    let modell: ChatModell
    @State private var bild: UIImage?
    @State private var laedt = false
    @State private var bildLaedt = false
    @State private var fehler: String?
    @State private var export: Exportdatei?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if Texte.istBild(d.typ) {
                Group {
                    if let bild {
                        Image(uiImage: bild).resizable().scaledToFit()
                    } else if let v = Vorschaubild.bild(d.vorschau) {
                        Image(uiImage: v).resizable().scaledToFit().blur(radius: 8)
                    } else {
                        Rectangle().fill(Color.rand).frame(height: 120)
                    }
                }
                .overlay { if bildLaedt { ProgressView().accessibilityLabel("Bild wird geladen") } }
                .frame(maxWidth: 240, maxHeight: 320)
                .clipShape(RoundedRectangle(cornerRadius: Tokens.radius))
                .accessibilityLabel(d.name)
            }
            HStack(spacing: 6) {
                Image(systemName: Texte.istBild(d.typ) ? "photo" : "doc")
                Text(d.name).lineLimit(1)
                Text(Texte.groesse(d.groesse)).foregroundStyle(Color.leise)
                Button { Task { await speichern() } } label: {
                    if laedt { HStack(spacing: 4) { ProgressView(); Text("Lädt …") } } else { Text("Speichern") }
                }
                .disabled(laedt)
            }
            .font(.footnote)
            Fehlerzeile(text: fehler)
        }
        .task {
            guard Texte.istBild(d.typ), bild == nil else { return }
            bildLaedt = true
            if let daten = try? await modell.dateiLaden(n) { bild = UIImage(data: daten) }
            bildLaedt = false
        }
        .fileExporter(isPresented: Binding(get: { export != nil }, set: { if !$0 { export = nil } }),
                      document: export, contentType: .data, defaultFilename: d.name) { _ in export = nil }
    }

    private func speichern() async {
        laedt = true
        defer { laedt = false }
        do {
            export = Exportdatei(daten: try await modell.dateiLaden(n))
        } catch {
            fehler = Fehlertext.von(error, sonst: "Die Datei konnte nicht geladen werden.")
        }
    }
}

struct Exportdatei: FileDocument {
    static var readableContentTypes: [UTType] { [.data] }
    var daten: Data
    init(daten: Data) { self.daten = daten }
    init(configuration: ReadConfiguration) throws { daten = configuration.file.regularFileContents ?? Data() }
    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper { FileWrapper(regularFileWithContents: daten) }
}

/// Self-destruct rule of this chat.
struct RegelBogen: View {
    let modell: ChatModell
    @Environment(\.dismiss) private var schliessen
    @State private var nachAnsehen: UInt64 = 0
    @State private var ungesehen: UInt64 = 0
    @State private var fehler: String?

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Text(modell.istGruppe
                         ? "Gilt für alle Mitglieder und wird verschlüsselt an die Gruppe übertragen."
                         : "Gilt für euch beide und wird verschlüsselt an \(modell.titel.isEmpty ? "deinen Kontakt" : modell.titel) übertragen.")
                        .font(.info).foregroundStyle(Color.leise)
                    Picker("Nach dem Lesen löschen nach", selection: $nachAnsehen) {
                        ForEach(Texte.wahl(regelWahlNachAnsehen(), aktuell: nachAnsehen), id: \.self) { Text(dauerText(ms: $0)).tag($0) }
                    }
                    Picker("Ungelesen löschen nach", selection: $ungesehen) {
                        ForEach(Texte.wahl(regelWahlUngesehen(), aktuell: ungesehen), id: \.self) { Text(dauerText(ms: $0)).tag($0) }
                    }
                }
                Section {
                    Button("Speichern") {
                        Task {
                            if await modell.regelSetzen(Regel(nachAnsehen: nachAnsehen, ungesehen: ungesehen)) { schliessen() } else { fehler = "Das hat nicht geklappt." }
                        }
                    }
                    if modell.regel != nil {
                        Button("Standard verwenden") {
                            Task { if await modell.regelSetzen(nil) { schliessen() } else { fehler = "Das hat nicht geklappt." } }
                        }
                    }
                    Fehlerzeile(text: fehler)
                }
            }
            .navigationTitle("Selbstlöschung für diesen Chat")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Abbrechen") { schliessen() } } }
            .onAppear {
                let r = modell.regel ?? modell.standardRegel ?? Regel(nachAnsehen: 86_400_000, ungesehen: 345_600_000)
                nachAnsehen = r.nachAnsehen
                ungesehen = r.ungesehen
            }
        }
        .presentationDetents([.medium, .large])
    }
}
