import ChatLogik
import Klient
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// Most images per pick (the klient core also caps a send at 20 attachments and 25 MB).
let maxBildauswahl = 20

/// Turns picked data into preview attachments (AE-21).
enum Anhangaufbereitung {
    /// Image re-encoded as JPEG (drops metadata such as the GPS position), with thumbnail.
    static func bild(_ daten: Data, typ: String = "image/jpeg", endung: String = "jpg") -> Auswahlanhang {
        if let b = UIImage(data: daten), let a = Self.bild(b) { return a }
        return Auswahlanhang(name: "bild.\(endung)", typ: typ, inhalt: daten, vorschau: nil)
    }

    static func bild(_ bild: UIImage) -> Auswahlanhang? {
        guard let jpeg = bild.jpegData(compressionQuality: 0.85) else { return nil }
        return Auswahlanhang(name: "bild.jpg", typ: "image/jpeg", inhalt: jpeg, vorschau: Vorschaubild.erzeugen(bild))
    }

    static func fotos(_ items: [PhotosPickerItem]) async -> [Auswahlanhang] {
        var ergebnis: [Auswahlanhang] = []
        for item in items {
            guard let daten = try? await item.loadTransferable(type: Data.self) else { continue }
            let typ = item.supportedContentTypes.first
            ergebnis.append(bild(daten, typ: typ?.preferredMIMEType ?? "image/jpeg",
                                 endung: typ?.preferredFilenameExtension ?? "jpg"))
        }
        return ergebnis
    }

    static func datei(_ url: URL) -> Auswahlanhang? {
        let zugriff = url.startAccessingSecurityScopedResource()
        defer { if zugriff { url.stopAccessingSecurityScopedResource() } }
        guard let daten = try? Data(contentsOf: url) else { return nil }
        let typ = UTType(filenameExtension: url.pathExtension)?.preferredMIMEType ?? "application/octet-stream"
        let vorschau = Texte.istBild(typ) ? UIImage(data: daten).flatMap(Vorschaubild.erzeugen) : nil
        return Auswahlanhang(name: url.lastPathComponent, typ: typ, inhalt: daten, vorschau: vorschau)
    }
}

/// Preview before sending (R-35): the picked images, remove single ones, einmal toggle, caption.
struct AnhangVorschau: View {
    @Bindable var modell: ChatModell
    @Environment(\.dismiss) private var schliessen

    private let spalten = [GridItem(.adaptive(minimum: 104), spacing: Tokens.Abstand.s)]

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: Tokens.Abstand.m) {
                    if let a = modell.auswahl {
                        LazyVGrid(columns: spalten, spacing: Tokens.Abstand.s) {
                            ForEach(a.anhaenge) { anhang in
                                Vorschaukachel(anhang: anhang) { modell.auswahl?.entfernen(anhang.id) }
                            }
                        }
                        Text(a.zusammenfassung)
                            .font(.info).foregroundStyle(Color.leise)
                            .accessibilityIdentifier("auswahl-summe")
                        if let problem = a.problem, !a.anhaenge.isEmpty {
                            Text(problem).font(.info).foregroundStyle(Color.gefahr)
                                .accessibilityIdentifier("auswahl-problem")
                        }
                        Toggle(isOn: Binding(get: { modell.auswahl?.einmal ?? false },
                                             set: { modell.auswahl?.einmal = $0 })) {
                            Label("Einmal ansehen", systemImage: a.einmal ? "1.circle.fill" : "1.circle")
                        }
                        .accessibilityIdentifier("auswahl-einmal")
                        if a.einmal { EinmalSendeHinweis() }
                        TextField("Bildunterschrift (optional)", text: $modell.entwurf, axis: .vertical)
                            .lineLimit(1...4)
                            .padding(.horizontal, Tokens.feldPolsterWaagrecht).padding(.vertical, 10)
                            .background(Color.flaeche, in: RoundedRectangle(cornerRadius: Tokens.radius))
                            .overlay(RoundedRectangle(cornerRadius: Tokens.radius).stroke(Color.feldRand))
                        if let f = modell.fehler {
                            Text(f).font(.info).foregroundStyle(Color.gefahr)
                        }
                    }
                }
                .padding(Tokens.Abstand.m)
            }
            .background(Color.hintergrund)
            .navigationTitle("Vorschau")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Abbrechen") { modell.auswahlVerwerfen() }
                        .accessibilityIdentifier("auswahl-abbrechen")
                }
                ToolbarItem(placement: .confirmationAction) {
                    if modell.sendet {
                        ProgressView()
                    } else {
                        Button("Senden") { Task { await modell.auswahlSenden() } }
                            .disabled(!(modell.auswahl?.sendbar ?? false))
                            .accessibilityIdentifier("auswahl-senden")
                    }
                }
            }
            .interactiveDismissDisabled(modell.sendet)
        }
    }
}

/// One square thumbnail with a remove button.
private struct Vorschaukachel: View {
    let anhang: Auswahlanhang
    let entfernen: () -> Void
    @State private var bild: UIImage?

    var body: some View {
        ZStack(alignment: .topTrailing) {
            Group {
                if let bild {
                    Image(uiImage: bild).resizable().scaledToFill()
                } else {
                    VStack(spacing: 4) {
                        Image(systemName: anhang.istBild ? "photo" : "doc").font(.title2)
                        Text(anhang.name).font(.caption2).lineLimit(2).multilineTextAlignment(.center)
                    }
                    .foregroundStyle(Color.leise).padding(6)
                }
            }
            .frame(minWidth: 0, maxWidth: .infinity, minHeight: 104, maxHeight: 104)
            .background(Color.flaeche)
            .clipShape(RoundedRectangle(cornerRadius: Tokens.radius))
            .overlay(RoundedRectangle(cornerRadius: Tokens.radius).stroke(Color.rand))
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(anhang.istBild ? "Bild, \(Texte.groesse(anhang.groesse))" : "\(anhang.name), \(Texte.groesse(anhang.groesse))")
            Button(action: entfernen) {
                Image(systemName: "xmark.circle.fill")
                    .font(.title3).symbolRenderingMode(.palette)
                    .foregroundStyle(.white, .black.opacity(0.6))
                    .frame(width: Tokens.tippflaeche, height: Tokens.tippflaeche)
            }
            .accessibilityLabel("Entfernen")
        }
        .task(id: anhang.id) {
            guard anhang.istBild else { return }
            let daten = anhang.inhalt
            bild = await Task.detached { UIImage(data: daten)?.preparingThumbnail(of: CGSize(width: 312, height: 312)) }.value
        }
    }
}

/// System camera (AE-21). The photo stays in memory and goes to the preview; nothing is saved
/// to the photo library or written to disk by the app.
struct KameraAufnahme: UIViewControllerRepresentable {
    let fertig: (UIImage?) -> Void

    func makeUIViewController(context: Context) -> UIImagePickerController {
        let p = UIImagePickerController()
        p.sourceType = .camera
        p.cameraCaptureMode = .photo
        p.mediaTypes = [UTType.image.identifier]
        p.delegate = context.coordinator
        return p
    }

    func updateUIViewController(_ uiViewController: UIImagePickerController, context: Context) {}

    func makeCoordinator() -> Koordinator { Koordinator(fertig: fertig) }

    final class Koordinator: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        let fertig: (UIImage?) -> Void
        init(fertig: @escaping (UIImage?) -> Void) { self.fertig = fertig }

        func imagePickerController(_ picker: UIImagePickerController,
                                   didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
            fertig(info[.originalImage] as? UIImage)
        }

        func imagePickerControllerDidCancel(_ picker: UIImagePickerController) { fertig(nil) }
    }
}
