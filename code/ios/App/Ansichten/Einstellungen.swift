import ChatLogik
import Klient
import SwiftUI

/// Settings (port of Einstellungen.svelte, plus Tor, emergency passphrase, wipe, blocked).
struct EinstellungenAnsicht: View {
    @Environment(AppModell.self) private var app
    @State private var modell: SicherheitsEinstellungen
    @State private var kopiert: String?

    init(klient: Klient) { _modell = State(initialValue: SicherheitsEinstellungen(klient: klient)) }

    var body: some View {
        Blatt {
            VStack(alignment: .leading, spacing: 4) {
                Text("Benutzername").font(.kartentitel)
                if modell.geladen {
                    Text(modell.name).font(.title3.weight(.semibold)).accessibilityIdentifier("eigener-name")
                } else {
                    Geruest(art: .zeilen, anzahl: 1)
                }
                Text("Unter diesem Namen finden dich deine Kontakte. Er lässt sich nicht ändern.").font(.info).foregroundStyle(Color.leise)
            }
            .karte()

            Text("Geräte").abschnitt()
            Einstellungskarte("Meine Geräte", "Nutze dein Konto auf mehreren Geräten. Kontakte, Gruppen und Einstellungen bleiben überall gleich.") {
                NavigationLink("Geräte verwalten", value: Ziel.geraete).buttonStyle(.zweit)
            }
            Einstellungskarte("Benachrichtigungen", "An oder aus und welcher Ton. Benachrichtigungen zeigen nur „Neue Nachricht“.") {
                NavigationLink("Benachrichtigungen einstellen", value: Ziel.benachrichtigungen).buttonStyle(.zweit)
                    .accessibilityIdentifier("benachrichtigungen-oeffnen")
            }

            Text("Einladungen").abschnitt()
            einladungen

            Text("Sicherheit").abschnitt()
            Einstellungskarte("Entsperren", "\(Geraeteschluessel.biometrieName), Passkey, Passphrase und automatisches Sperren.") {
                NavigationLink("Entsperren einstellen", value: Ziel.entsperren).buttonStyle(.zweit)
            }
            TorKarte()
            SicherheitsKarten(modell: modell)
            Einstellungskarte("Sicherheitsprüfung", "KI-gestützte Sicherheitsprüfung, kein professionelles Audit.") {
                NavigationLink("Mehr zur Sicherheit", value: Ziel.sicherheit).buttonStyle(.zweit)
            }
            Einstellungskarte("Rechtliches", "Was der Server speichert, welche Dienstleister beteiligt sind, wie du alles löschst und welche Regeln im Chat gelten.") {
                HStack {
                    Link("Datenschutzerklärung", destination: URL(string: Adressen.datenschutz)!).buttonStyle(.zweit)
                    Link("Impressum", destination: URL(string: Adressen.impressum)!).buttonStyle(.zweit)
                }
                Link("Nutzungsbedingungen", destination: URL(string: Adressen.nutzungsbedingungen)!).buttonStyle(.zweit)
            }
            Einstellungskarte("Hilfe und Kontakt", "Fragen, Fehler oder Missbrauch melden: Schreib uns eine E-Mail. Nachrichten aus Chats meldest du direkt im Chat über „Melden“.") {
                Link("E-Mail an den Support", destination: URL(string: Adressen.support)!).buttonStyle(.zweit)
                    .accessibilityIdentifier("support")
            }
            if !modell.blockierte.isEmpty {
                Einstellungskarte("Blockiert", "Kontaktanfragen dieser Konten werden verworfen. Nach dem Freigeben könnt ihr euch wieder hinzufügen.") {
                    ForEach(modell.blockierte, id: \.identitaet) { b in
                        HStack {
                            Text(b.name)
                            Spacer()
                            Button("Freigeben") { Task { await modell.blockierungAufheben(b) } }.font(.info)
                        }
                    }
                }
            }

            Text("Konto").abschnitt()
            KontoLoeschenKarte(modell: modell)
            if let m = modell.meldung { Text(m).foregroundStyle(Color.gut) }
            Fehlerzeile(text: modell.fehler)
            Text("mmd. chat \(Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "") · Kern \(kernVersion())")
                .font(.footnote).foregroundStyle(Color.leise)
            Button("Jetzt sperren") { Task { await app.sperren() } }.buttonStyle(.zweit)
        }
        .navigationTitle("Einstellungen")
        .task {
            await modell.laden()
            await modell.einladungenLaden()
        }
    }

    @ViewBuilder private var einladungen: some View {
        Einstellungskarte("Einladung erstellen", "Mit einem Einladungscode kann sich jemand neu registrieren. Er gilt 7 Tage und nur einmal.") {
            if let e = modell.neueEinladung, let code = e.code {
                QrCodeBild(text: modell.einladungLink(code), beschriftung: "QR-Code der Einladung").frame(maxWidth: .infinity)
                Text(code).font(.body.monospaced()).textSelection(.enabled).accessibilityLabel("Einladungscode")
                HStack {
                    Button("Code kopieren") { UIPasteboard.general.string = code; kopiert = "Code kopiert" }.buttonStyle(.zweit)
                    ShareLink("Teilen", item: URL(string: modell.einladungLink(code))!).buttonStyle(.zweit)
                }
                if let kopiert { Text(kopiert).font(.info).foregroundStyle(Color.gut) }
            }
            Button(modell.laeuft ? "Wird erstellt …" : (modell.neueEinladung == nil ? "Einladung erstellen" : "Weitere Einladung erstellen")) {
                Task { await modell.einladungErstellen() }
            }
            .buttonStyle(.haupt).disabled(modell.laeuft)
        }
        if !modell.einladungenGeladen { Geruest(art: .karten, anzahl: 1) }
        if let l = modell.einladungen, !l.einladungen.isEmpty {
            Einstellungskarte("Offene Einladungen", "\(l.einladungen.count) von \(l.max) offen. Eine zurückgezogene Einladung kann niemand mehr nutzen.") {
                ForEach(l.einladungen, id: \.id) { e in
                    HStack {
                        VStack(alignment: .leading) {
                            Text(e.code ?? "Auf einem anderen Gerät erstellt").font(.footnote.monospaced())
                            Text("gültig bis \(Zeit.tagMonat(ms: UInt64(max(0, e.ablaufTag)) * 86_400_000))").font(.footnote).foregroundStyle(Color.leise)
                        }
                        Spacer()
                        Button("Zurückziehen") { Task { await modell.einladungZurueckziehen(e) } }.font(.info)
                    }
                }
            }
        }
    }
}

/// Card with title and explanation used across the settings screens.
struct Einstellungskarte<Inhalt: View>: View {
    let titel: String
    let text: String
    @ViewBuilder let inhalt: () -> Inhalt

    init(_ titel: String, _ text: String, @ViewBuilder _ inhalt: @escaping () -> Inhalt) {
        self.titel = titel
        self.text = text
        self.inhalt = inhalt
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
            Text(titel).font(.kartentitel)
            Text(text).font(.info).foregroundStyle(Color.leise)
            inhalt()
        }
        .karte()
    }
}
