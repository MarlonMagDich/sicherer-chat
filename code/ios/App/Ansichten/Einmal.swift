import ChatLogik
import Klient
import SwiftUI
import UniformTypeIdentifiers

/// Honest note shown while composing a one-time message (AE-04).
struct EinmalSendeHinweis: View {
    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text("Einmal-Nachricht").font(.footnote.weight(.semibold))
            Text("Text, Bild oder Datei lässt sich nur ein einziges Mal öffnen und ist danach auf allen Geräten weg – auch bei dir. Bildschirmfotos oder ein Foto mit einem anderen Gerät kann Sicherer Chat nicht verhindern.")
                .font(.footnote).foregroundStyle(Color.leise)
                .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("einmal-hinweis")
    }
}

/// Bubble content of a one-time message: placeholder, tap to open.
struct EinmalBlase: View {
    let n: NachrichtAnsicht
    var oeffnen: () -> Void

    var body: some View {
        let text = ChatModell.einmalText(n)
        if ChatModell.einmalOeffenbar(n) {
            Button(action: oeffnen) {
                Label(text, systemImage: "1.circle")
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("einmal-oeffnen")
        } else {
            Label(text, systemImage: n.geoeffnet ? "checkmark.circle" : "1.circle")
                .foregroundStyle(n.eigen ? Color.knopfText : Color.leise)
                .accessibilityIdentifier("einmal-platzhalter")
        }
    }
}

/// Opened one-time content, full screen; closing deletes it for good.
struct EinmalAnsicht: View {
    let inhalt: EinmalInhalt
    var schliessen: () -> Void
    @State private var bildschirmfoto = false

    var body: some View {
        NavigationStack {
            Blatt {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Nur jetzt sichtbar").font(.footnote.weight(.semibold))
                    Text(Fensterschutz.aktiv
                         ? "Nach dem Schließen ist diese Nachricht weg – auch auf deinen anderen Geräten. Auf Bildschirmfotos ist sie nicht zu sehen; ein Foto mit einem anderen Gerät kann Sicherer Chat nicht verhindern."
                         : "Nach dem Schließen ist diese Nachricht weg – auch auf deinen anderen Geräten. Bildschirmfotos kann Sicherer Chat nicht verhindern, und der Absender erfährt davon nichts.")
                        .font(.footnote).foregroundStyle(Color.leise)
                }
                if bildschirmfoto {
                    Text(Bildschutz.bildschirmfotoText(geschuetzt: Fensterschutz.aktiv))
                        .font(.info).warnkasten()
                }
                if let d = inhalt.datei {
                    if let s = inhalt.dauer {
                        // One-time voice message (AE-21): closes – and is deleted – after playing.
                        SprachSpieler(daten: d, sekunden: Int(s), amEnde: schliessen)
                        Text("Wird nach dem Abspielen gelöscht.").font(.info).foregroundStyle(Color.leise)
                    } else if let typ = inhalt.dateityp, Texte.istBild(typ), let bild = UIImage(data: d) {
                        Image(uiImage: bild).resizable().scaledToFit()
                            .clipShape(RoundedRectangle(cornerRadius: Tokens.radius))
                            .accessibilityLabel(inhalt.dateiname ?? "Bild")
                    } else {
                        HStack {
                            Image(systemName: "doc")
                            Text(inhalt.dateiname ?? "Datei")
                            Text(Texte.groesse(UInt64(d.count))).foregroundStyle(Color.leise)
                        }
                        Text("Dateien einer Einmal-Nachricht lassen sich nicht speichern.")
                            .font(.info).foregroundStyle(Color.leise)
                    }
                }
                if !inhalt.text.isEmpty {
                    Text(inhalt.text).font(.title3).accessibilityIdentifier("einmal-text")
                }
            }
            .navigationTitle("Einmal-Nachricht")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Schließen", action: schliessen).accessibilityIdentifier("einmal-schliessen")
                }
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: UIApplication.userDidTakeScreenshotNotification)) { _ in
            bildschirmfoto = true
        }
    }
}
