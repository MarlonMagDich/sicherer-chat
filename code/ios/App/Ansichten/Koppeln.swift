import ChatLogik
import Klient
import SwiftUI

/// New device: link to an existing account (port of Koppeln.svelte).
struct KoppelnAnsicht: View {
    @Environment(AppModell.self) private var app
    @State private var modell: Koppeln

    init(klient: Klient) { _modell = State(initialValue: Koppeln(klient: klient)) }

    var body: some View {
        Blatt {
            Text("Mit bestehendem Konto verbinden").titel()
            switch modell.phase {
            case .code:
                Text("Öffne Sicherer Chat auf einem Gerät, das schon angemeldet ist, gehe zu Einstellungen → Geräte → „Gerät hinzufügen“ und scanne diesen Code.")
                if let qr = modell.qr {
                    QrCodeBild(text: qr, beschriftung: "Code zum Verbinden dieses Geräts")
                        .frame(maxWidth: .infinity)
                    Text("Warte auf dein anderes Gerät … Der Code gilt bis \(Zeit.uhr(modell.gueltigBis)) Uhr und nur einmal.")
                        .foregroundStyle(Color.leise)
                } else if modell.fehler == nil {
                    Text("Code wird erstellt …").foregroundStyle(Color.leise)
                }
            case .abgelaufen:
                Text("Der Code ist nicht mehr gültig.")
                Button("Neuen Code anzeigen") { modell.starten() }.buttonStyle(.haupt)
            case .passphrase:
                passphrase
            }
            Fehlerzeile(text: modell.fehler)
            Button("Zurück") {
                modell.abbrechen()
                app.zu(.willkommen)
            }
            .buttonStyle(.zweit).disabled(modell.laeuft)
        }
        .onAppear { modell.starten() }
        .onDisappear { modell.abbrechen() }
    }

    private var passphrase: some View {
        VStack(alignment: .leading, spacing: Tokens.Abstand.m) {
            Text("Dein anderes Gerät hat den Code gescannt. Lege jetzt eine Passphrase für dieses Gerät fest.")
            Feld(titel: "Passphrase", info: modell.staerkeText,
                 infoFarbe: (modell.staerke?.stufe ?? 0) >= 2 ? .gut : .leise) {
                SecureField("", text: $modell.passphrase).passphraseEingabe().textContentType(.newPassword)
            }
            Feld(titel: "Passphrase wiederholen",
                 info: modell.stimmtNichtUeberein ? "Die Passphrasen stimmen nicht überein." : nil,
                 infoFarbe: .gefahr, ungueltig: modell.stimmtNichtUeberein) {
                SecureField("", text: $modell.wiederholung).passphraseEingabe().textContentType(.newPassword)
            }
            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                Text("Die Passphrase schützt nur dieses Gerät und verlässt es nie. Sie darf sich von der auf deinen anderen Geräten unterscheiden.")
                Toggle("Verstanden, ich bewahre die Passphrase sicher auf.", isOn: $modell.verstanden)
            }
            .warnkasten()
            AufbewahrungsHinweis()
            Button(modell.laeuft ? "Wird verbunden …" : "Gerät verbinden") {
                Task { if await modell.abschliessen() { await app.entsperrt() } }
            }
            .buttonStyle(.haupt).disabled(!modell.abschliessenMoeglich)
        }
    }
}
