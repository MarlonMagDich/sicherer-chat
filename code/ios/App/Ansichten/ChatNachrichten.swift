import ChatLogik
import Klient
import SwiftUI
import UniformTypeIdentifiers

/// Message list of a chat: day separators, bubbles, attachments.
struct NachrichtenListe: View {
    let modell: ChatModell

    var body: some View {
        ScrollViewReader { leser in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: Tokens.Abstand.s) {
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
                        if n.system {
                        Systemzeile(text: n.text).id(n.id)
                    } else {
                        Blase(n: n, gruppe: modell.istGruppe, modell: modell).id(n.id)
                    }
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
    }
}

/// Centered notice inside the message list (screenshot notice, AE-20).
struct Systemzeile: View {
    let text: String

    var body: some View {
        Label(text, systemImage: "camera.viewfinder")
            .font(.footnote).foregroundStyle(Color.leise)
            .multilineTextAlignment(.center)
            .frame(maxWidth: .infinity)
            .padding(.vertical, Tokens.Abstand.xs)
            .accessibilityIdentifier("systemzeile")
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
                    if let d = n.datei {
                        if let s = d.dauer {
                            SprachAnhang(n: n, sekunden: Int(s), modell: modell)
                        } else {
                            Anhang(n: n, d: d, modell: modell)
                        }
                    }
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
            // AE-20: only own messages, only „für alle“ (no local-only delete).
            .contextMenu {
                if n.eigen {
                    Button("Für alle löschen", systemImage: "trash", role: .destructive) { loeschenFrage = true }
                        .accessibilityIdentifier("fuer-alle-loeschen")
                }
            }
            Text(meta).font(.caption).foregroundStyle(Color.leise)
        }
        .frame(maxWidth: .infinity, alignment: n.eigen ? .trailing : .leading)
        .padding(n.eigen ? .leading : .trailing, 40)
        .accessibilityElement(children: .contain)
        .confirmationDialog("Nachricht für alle löschen?", isPresented: $loeschenFrage, titleVisibility: .visible) {
            Button("Für alle löschen", role: .destructive) { Task { await modell.fuerAlleLoeschen(n) } }
                .accessibilityIdentifier("loeschen-bestaetigen")
            Button("Abbrechen", role: .cancel) {}
        } message: {
            Text(gruppe
                 ? "Die Nachricht wird bei dir und bei allen Mitgliedern gelöscht."
                 : "Die Nachricht wird bei dir und bei deinem Kontakt gelöscht.")
        }
    }

    @State private var loeschenFrage = false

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
