import ChatLogik
import Klient
import SwiftUI

/// Own devices (port of Geraete.svelte).
struct GeraeteAnsicht: View {
    @State var modell: GeraeteModell
    @State private var offen: Int64?
    @State private var neuerName = ""
    @State private var entfernen: GeraetAnsicht?

    var body: some View {
        Blatt {
            Text("Geräte").titel()
            Text("Alle deine Geräte gehören zum selben Konto. Jedes bekommt deine Nachrichten, Kontakte und Gruppen.")
            if let m = modell.meldung { Text(m).foregroundStyle(Color.gut) }
            Fehlerzeile(text: modell.fehler)
            if !modell.geladen { Text("Geräte werden geladen …").foregroundStyle(Color.leise) }
            ForEach(modell.geraete, id: \.id) { g in
                VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                    HStack {
                        Text(GeraeteModell.name(g)).font(.body.weight(.semibold))
                        Spacer()
                        Button("Ändern") { offen = offen == g.id ? nil : g.id; neuerName = g.name }.font(.info)
                    }
                    HStack(spacing: 6) {
                        if g.dieses { Marke(text: "Dieses Gerät") }
                        Text("Hinzugefügt am \(Zeit.tag(Zeit.ausTag(g.tag)))").font(.footnote).foregroundStyle(Color.leise)
                    }
                    if offen == g.id {
                        Feld(titel: "Gerätename") { TextField("z. B. iPad", text: $neuerName) }
                        Button("Umbenennen") { Task { await modell.umbenennen(g, neuerName); offen = nil } }
                            .buttonStyle(.zweit).disabled(neuerName.trimmingCharacters(in: .whitespaces).isEmpty)
                        if !g.dieses {
                            Text("Das Gerät verliert sofort den Zugang zu deinen Chats und kann keine neuen Nachrichten mehr lesen. Beim nächsten Verbinden löscht es alle Chat-Daten – auch wenn du es verloren hast.")
                                .font(.info)
                            Button("Gerät entfernen") { entfernen = g }.buttonStyle(.gefahr)
                        }
                    }
                }
                .karte()
            }
            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                Text("Gerät hinzufügen").font(.kartentitel)
                switch modell.koppeln {
                case .aus:
                    Text("Verbinde ein weiteres Handy oder Tablet mit deinem Konto.").font(.info)
                    Button("Gerät hinzufügen") { modell.scannenStarten() }.buttonStyle(.haupt)
                case .scannen:
                    Text("Öffne Sicherer Chat auf dem neuen Gerät, wähle „Mit bestehendem Konto verbinden“ und scanne den angezeigten Code.")
                        .font(.info)
                    QrScanner { text, _ in
                        Task { _ = await modell.gescannt(text) }
                        return true
                    }
                    Button("Abbrechen") { modell.abbrechen() }.buttonStyle(.zweit)
                case .laeuft:
                    Text("Code gelesen. Lege auf dem neuen Gerät jetzt die Passphrase fest …").font(.info)
                    ProgressView()
                case let .fertig(t):
                    Text(t).foregroundStyle(Color.gut)
                }
            }
            .karte()
        }
        .navigationBarTitleDisplayMode(.inline)
        .task { await modell.laden() }
        .ladeAnzeige(modell.istLaden)
        .confirmationDialog("Gerät entfernen?", isPresented: Binding(get: { entfernen != nil }, set: { if !$0 { entfernen = nil } }),
                            titleVisibility: .visible, presenting: entfernen) { g in
            Button("Gerät entfernen", role: .destructive) { Task { await modell.entfernen(g); offen = nil } }
            Button("Abbrechen", role: .cancel) {}
        } message: { g in
            Text("\(GeraeteModell.name(g)) verliert sofort den Zugang und löscht beim nächsten Verbinden alle Chat-Daten.")
        }
    }
}

/// Delete the account (server and this device), confirmed by typing the user name.
struct KontoLoeschenKarte: View {
    @Environment(AppModell.self) private var app
    let modell: SicherheitsEinstellungen
    @State private var loeschenOffen = false
    @State private var loeschName = ""

    var body: some View {
        Einstellungskarte("Konto löschen", "Löscht dein Konto auf dem Server und alle Daten auf diesem Gerät. Das lässt sich nicht rückgängig machen.") {
            if loeschenOffen {
                Feld(titel: "Zur Bestätigung deinen Benutzernamen eingeben") {
                    TextField("", text: $loeschName).textInputAutocapitalization(.never).autocorrectionDisabled()
                }
                HStack {
                    Button(modell.laeuft ? "Wird gelöscht …" : "Endgültig löschen") {
                        Task { if await modell.kontoLoeschen() { app.zurueckgesetzt(hinweis: "Dein Konto ist gelöscht.") } }
                    }
                    .buttonStyle(.gefahr).disabled(modell.laeuft || loeschName != modell.name)
                    Button("Abbrechen") { loeschenOffen = false; loeschName = "" }.buttonStyle(.zweit)
                }
            } else {
                Button("Konto löschen …") { loeschenOffen = true }.buttonStyle(.gefahr)
            }
        }
        }
}
