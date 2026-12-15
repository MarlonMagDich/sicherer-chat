import ChatLogik
import Klient
import SwiftUI

/// Composer of a chat: attachment menu, one-time toggle, text field, send button.
struct ChatEingabe: View {
    @Bindable var modell: ChatModell
    @Binding var fotoWahl: Bool
    @Binding var dateiWahl: Bool
    @Binding var kamera: Bool
    @FocusState private var eingabe: Bool
    @State private var aufnahme = Sprachaufnahme()

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Fehlerzeile(text: modell.fehler ?? aufnahme.fehler)
            if modell.beendet {
                Text(modell.istGruppe
                     ? "Du bist nicht mehr Mitglied dieser Gruppe. Es können keine Nachrichten mehr gesendet werden."
                     : "Dieser Chat wurde beendet. Es können keine Nachrichten mehr gesendet werden.")
                    .font(.info).foregroundStyle(Color.leise)
            } else {
                if modell.einmal {
                    EinmalSendeHinweis()
                }
                if aufnahme.laeuft {
                    AufnahmeLeiste(aufnahme: aufnahme, modell: modell)
                } else {
                HStack(alignment: .bottom, spacing: Tokens.Abstand.s) {
                    Menu {
                        Button("Bilder", systemImage: "photo.on.rectangle") { fotoWahl = true }
                        if UIImagePickerController.isSourceTypeAvailable(.camera) {
                            Button("Kamera", systemImage: "camera") { kamera = true }
                        }
                        Button("Datei", systemImage: "doc") { dateiWahl = true }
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
                    // Empty draft: microphone for a voice message (R-36) instead of „Senden“.
                    if modell.entwurf.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !modell.sendet {
                        Button { Task { _ = await aufnahme.starten() } } label: {
                            Image(systemName: "mic.circle.fill").font(.title)
                                .frame(width: Tokens.tippflaeche, height: Tokens.tippflaeche)
                        }
                        .foregroundStyle(modell.pausiert ? Color.leise : Color.akzent)
                        .disabled(modell.pausiert)
                        .accessibilityLabel("Sprachnachricht aufnehmen")
                        .accessibilityIdentifier("aufnehmen")
                    } else {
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
            }
        }
        .padding(.horizontal, Tokens.Abstand.m).padding(.vertical, Tokens.Abstand.s)
        .background(Color.kopf).background(.regularMaterial)
        .onAppear { Sprachaufnahme.resteEntfernen() }
        .onDisappear { if aufnahme.laeuft { aufnahme.abbrechen() } }
    }
}
