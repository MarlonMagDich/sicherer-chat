import ChatLogik
import Klient
import SwiftUI

/// „App (geprüft)“ / „Gerät mit Warnung“ (BA-21 device confirmation).
struct GeraetestufeMarke: View {
    let stufe: Geraetestufe
    @State private var erklaerung = false

    var body: some View {
        Button { erklaerung = true } label: {
            Marke(text: Texte.geraetestufe(stufe), ton: stufe == .app ? .gut : .gefahr)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("geraetestufe")
        .alert(Texte.geraetestufe(stufe), isPresented: $erklaerung) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(stufe == .app
                 ? "Alle Geräte dieses Kontakts sind echte Sicherer-Chat-Apps; der Server hat das beim Einrichten geprüft (App Attest bzw. Play Integrity)."
                 : "Mindestens ein Gerät dieses Kontakts konnte nicht als unveränderte App bestätigt werden – etwa ein gejailbreaktes oder gerootetes Gerät. Nachrichten bleiben verschlüsselt, aber auf so einem Gerät kann die Verschlüsselung umgangen werden.")
        }
    }
}

/// Notice when a known contact added a device (BA-21 T05); no pause, just information.
struct NeuesGeraetHinweis: View {
    @Environment(AppModell.self) private var app
    let name: String
    let gruppe: String
    @State private var weg = false

    var body: some View {
        if !weg {
            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                Text("Neues Gerät").font(.kartentitel)
                Text("\(name) nutzt ein weiteres Gerät. Wenn ihr euch nicht sicher seid, ob es wirklich \(name) gehört, fragt nach oder vergleicht die Sicherheitsnummer erneut.")
                    .font(.info)
                Button("Verstanden") {
                    weg = true
                    Task { _ = try? await app.klient?.neuesGeraetGesehen(gruppe: gruppe) }
                }
                .buttonStyle(Knopfstil(art: .zweit, breit: false))
            }
            .warnkasten()
            .accessibilityIdentifier("neues-geraet")
        }
    }
}
