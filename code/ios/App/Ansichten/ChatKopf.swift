import ChatLogik
import Klient
import SwiftUI

/// Chat header part: warnings above the messages and the self-destruct rule sheet.
struct ChatWarnungen: View {
    let modell: ChatModell

    var body: some View {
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
