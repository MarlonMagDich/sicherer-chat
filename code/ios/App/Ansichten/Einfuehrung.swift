import ChatLogik
import SwiftUI

/// Three-page tutorial after registration (port of Einfuehrung.svelte).
struct Einfuehrung: View {
    @Environment(AppModell.self) private var app
    @State private var seite = 1
    @State private var name = ""

    var body: some View {
        Blatt {
            Text("Schritt \(seite) von 3").font(.info).foregroundStyle(Color.leise)
                .accessibilityIdentifier("einfuehrung-schritt")
            switch seite {
            case 1:
                Text(name.isEmpty ? "Willkommen!" : "Willkommen, \(name)!").titel()
                Text("Dein Konto ist fertig. In zwei kurzen Schritten zeigen wir dir, wie du Leute hinzufügst und schreibst.")
                TorHinweis()
                if let k = app.klient, Geraeteschluessel.verfuegbar {
                    FaceIdAngebot(modell: Entsperrwege(klient: k))
                }
            case 2:
                Text("Leute hinzufügen").titel()
                Text("Öffne unten Kontakte und wähle unter „Kontakt hinzufügen“:")
                Punkt("Persönlich (QR)", "– ihr scannt gegenseitig eure QR-Codes. Am sichersten, weil ihr euch dabei seht.")
                Punkt("Per Benutzername", "– du schickst eine Anfrage, die dein Kontakt annehmen oder ablehnen kann.")
                Punkt("Per Einladungscode", "– du schickst einen Code oder Link, zum Beispiel per Nachricht.")
            default:
                Text("Schreiben").titel()
                Text("Tippe in Chats auf einen Kontakt, schreib unten deine Nachricht und tippe auf den Pfeil. Bilder und Dateien schickst du über die Büroklammer.")
                Text("Mit Neue Gruppe schreibst du mit bis zu 50 Leuten.")
                Text("Nachrichten löschen sich von selbst: standardmäßig einen Tag nach dem Ansehen. Das kannst du in den Einstellungen und für jeden Chat ändern.")
                Text("Einmal-Nachrichten kann dein Kontakt nur ein einziges Mal öffnen – danach sind sie weg.")
            }
            Spacer(minLength: Tokens.Abstand.l)
            Button(seite < 3 ? "Weiter" : "Los geht’s") {
                if seite < 3 { seite += 1 } else { Task { await app.einfuehrungFertig() } }
            }
            .buttonStyle(.haupt).accessibilityIdentifier("einfuehrung-weiter")
            if seite > 1 {
                Button("Zurück") { seite -= 1 }.buttonStyle(.zweit)
            }
        }
        .task { name = (try? await app.klient?.benutzername()) ?? "" }
    }
}

/// Offer to unlock with Face ID (recommended) right after registration.
struct FaceIdAngebot: View {
    @State var modell: Entsperrwege

    var body: some View {
        VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
            Text("Mit \(Geraeteschluessel.biometrieName) entsperren").font(.kartentitel)
            Text("Empfohlen: Der Schlüssel bleibt im Secure Enclave dieses iPhones – nicht synchronisiert und in keinem Backup. Die Passphrase bleibt deine Reserve.")
                .font(.info).foregroundStyle(Color.leise)
            if modell.mitGeraet {
                Marke(text: "Eingerichtet", ton: .gut)
            } else {
                Button("\(Geraeteschluessel.biometrieName) einrichten") { Task { await modell.geraetEinrichten(freigabe: Geraeteschluessel.freigeben) } }
                    .buttonStyle(.haupt).disabled(modell.laeuft)
            }
            Fehlerzeile(text: modell.fehler)
        }
        .karte()
        .task { await modell.laden() }
    }
}
