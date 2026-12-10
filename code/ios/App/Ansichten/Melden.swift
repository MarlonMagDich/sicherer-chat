import ChatLogik
import Klient
import SwiftUI

/// Report (port of Melden.svelte).
struct MeldenAnsicht: View {
    @Environment(\.dismiss) private var zurueck
    @State var modell: MeldenModell
    @State private var danke: String?

    var body: some View {
        Blatt {
            Text(modell.istKontakt ? "\(modell.titel) melden" : "Gruppe melden").titel()
            if let danke {
                Text(danke).foregroundStyle(Color.gut)
                Button("Fertig") { zurueck() }.buttonStyle(.haupt)
            } else {
                Text("Die ausgewählten Nachrichten werden auf diesem Gerät verschlüsselt und an den Betreiber geschickt. Nur der Betreiber kann die Meldung lesen; \(modell.istKontakt ? modell.titel : "die Gruppe") erfährt nichts davon. Bilder und Dateien werden nur mit Namen gemeldet, nicht mit Inhalt.")
                    .font(.info).karte()
                Text("Nachrichten auswählen").font(.kartentitel)
                if !modell.geladen { Text("Lädt …").foregroundStyle(Color.leise) }
                if modell.geladen && modell.empfangen.isEmpty {
                    Text("In diesem Chat gibt es keine empfangenen Nachrichten, die du melden könntest.").foregroundStyle(Color.leise)
                }
                ForEach(modell.empfangen, id: \.id) { n in
                    Button { modell.umschalten(n.id) } label: {
                        HStack(alignment: .top) {
                            Image(systemName: modell.gewaehlt.contains(n.id) ? "checkmark.square.fill" : "square")
                            VStack(alignment: .leading, spacing: 2) {
                                Text("\(modell.istKontakt ? modell.titel : (n.absender ?? "Unbekannt")) · \(Zeit.melde(ms: n.zeitMs))")
                                    .font(.footnote).foregroundStyle(Color.leise)
                                Text(n.datei.map { "Datei: \($0.name)" + (n.text.isEmpty ? "" : " – \(n.text)") } ?? n.text)
                                    .lineLimit(3)
                            }
                        }
                    }
                    .buttonStyle(.plain)
                }
                Text(modell.zaehler).font(.info).foregroundStyle(Color.leise)
                Picker("Grund", selection: $modell.grund) {
                    ForEach(meldegruende(), id: \.self) { Text(meldegrundText(g: $0)).tag($0) }
                }
                Feld(titel: "Anmerkung (freiwillig)") {
                    TextField("", text: $modell.kommentar, axis: .vertical).lineLimit(2...5)
                }
                if modell.istKontakt {
                    Toggle("\(modell.titel) außerdem blockieren", isOn: $modell.auchBlockieren)
                }
                Fehlerzeile(text: modell.fehler)
                Button(modell.laeuft ? "Wird gesendet …" : "Meldung senden") {
                    Task { danke = await modell.senden() }
                }
                .buttonStyle(.gefahr).disabled(modell.laeuft || modell.empfangen.isEmpty)
                Button("Abbrechen") { zurueck() }.buttonStyle(.zweit)
            }
        }
        .navigationBarTitleDisplayMode(.inline)
        .task { await modell.laden() }
        .ladeAnzeige(modell.istLaden)
    }
}
