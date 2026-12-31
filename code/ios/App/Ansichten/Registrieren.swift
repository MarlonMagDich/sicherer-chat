import ChatLogik
import Klient
import SwiftUI
import UniformTypeIdentifiers

/// Account creation in guided steps (port of Registrieren.svelte, BA-16 content).
struct RegistrierenAnsicht: View {
    @Environment(AppModell.self) private var app
    @State var modell: Registrierung
    @State private var fragt = false

    var body: some View {
        ScrollViewReader { leser in
            Blatt {
                Text("Konto erstellen").titel()
                switch modell.schritt {
                case .frage: frage
                case .hinweise: hinweise
                case .formular: formular
                case .abfrage: abfrage
                }
            }
            .animation(.default, value: modell.schritt)
            // An invite link opened, or expired, while this screen is up (FE-15).
            .onChange(of: app.links.konto) { _, neu in modell.linkUebernehmen(neu?.code) }
            // AE-20: back on the form with an error (e.g. wrong recall answer) → jump to the error.
            .onChange(of: modell.schritt) { _, _ in zumFehler(leser) }
            .onChange(of: modell.fehler) { _, _ in zumFehler(leser) }
        }
    }

    private func zumFehler(_ leser: ScrollViewProxy) {
        guard modell.schritt == .formular, modell.fehler != nil else { return }
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(350))
            withAnimation { leser.scrollTo(Self.formularFehler, anchor: .center) }
        }
    }

    static let formularFehler = "formular-fehler"

    private var frage: some View {
        VStack(alignment: .leading, spacing: Tokens.Abstand.m) {
            Text("Möchtest du Benachrichtigungen?").abschnitt()
            Text("Bei einer neuen Nachricht zeigt dein Gerät nur „Neue Nachricht“ – ohne Absender und ohne Inhalt. Du kannst das später in den Einstellungen ändern.")
            Text("Benachrichtigungen laufen über Apple. Apple sieht, dass und wann dein Gerät eine Benachrichtigung bekommt – nicht von wem und nicht den Inhalt.")
                .font(.info).foregroundStyle(Color.leise)
            Text(torTexte().pushHinweis).font(.info).foregroundStyle(Color.leise)
            Text("Ohne Benachrichtigungen holt der Chat neue Nachrichten nur ab, solange er geöffnet ist – du erfährst dann erst beim nächsten Öffnen davon.")
            Button("Ja, benachrichtigen") {
                fragt = true
                Task {
                    _ = await Mitteilungen.anfragen()
                    fragt = false
                    modell.schritt = .hinweise
                }
            }
            .buttonStyle(.haupt).disabled(fragt)
            Button("Nein, danke") { modell.schritt = .hinweise }.buttonStyle(.zweit).disabled(fragt)
            Button("Zurück") { app.zu(.willkommen) }.buttonStyle(.zweit)
        }
    }

    private var hinweise: some View {
        VStack(alignment: .leading, spacing: Tokens.Abstand.m) {
            Text("Gut zu wissen").abschnitt()
            Punkt("Nur auf diesem Gerät.", "Konto, Kontakte und Nachrichten liegen verschlüsselt auf diesem iPhone – nicht in der iCloud und nicht im Backup. Löschst du die App, sind sie hier weg.")
            Punkt("Neues Handy?", "Verbinde es mit deinem Konto: auf dem alten Gerät unter Einstellungen → Geräte → „Gerät hinzufügen“, auf dem neuen „Mit bestehendem Konto verbinden“.")
            Punkt("Mehrere Geräte.", "Auf dieselbe Weise nutzt du den Chat gleichzeitig auf Handy und Tablet.")
            TorHinweis()
            Punkt("Verschlüsselt auf dem Gerät.", "Was auf deinem Gerät gespeichert ist, ist mit AES-256 verschlüsselt; den Schlüssel leitet Argon2id aus deiner Passphrase ab. Symmetrische Verschlüsselung mit 256 Bit gilt nach heutigem Stand auch gegen Quantencomputer als sicher – so gut wie deine Passphrase und wie sicher du sie aufbewahrst.")
            Button("Verstanden, weiter") { modell.schritt = .formular }.buttonStyle(.haupt)
            Button("Zurück") { modell.schritt = .frage }.buttonStyle(.zweit)
        }
    }

    private var formular: some View {
        VStack(alignment: .leading, spacing: Tokens.Abstand.m) {
            Text("Kein Telefon, keine E-Mail: nur ein Benutzername und eine Passphrase, die dieses Gerät schützt.")
                .foregroundStyle(Color.leise)
            Feld(titel: "Einladungscode", info: "Den Code bekommst du von jemandem, der den Chat schon nutzt.") {
                TextField("xxxx-xxxx-xxxx-xxxx-xxxx-xxxx-xxxx-xxxx", text: $modell.einladung)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                    .accessibilityIdentifier("einladung")
                    .onChange(of: modell.einladung) { _, _ in modell.einladungGeaendert() }
            }
            let info = modell.nameInfo
            Feld(titel: "Benutzername", info: info.text, infoFarbe: info.ton.farbe,
                 ungueltig: modell.namePruefung == .ungueltig || modell.namePruefung == .vergeben) {
                TextField("", text: $modell.name)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                    .textContentType(.username)
                    .accessibilityIdentifier("benutzername")
            }
            Text("Am besten nicht deinen Klarnamen verwenden.")
                .font(.info).foregroundStyle(Color.leise)
                .accessibilityIdentifier("klarnamen-hinweis")
            PassphraseKarte(vorschlag: modell.vorschlag) { modell.neuerVorschlag() }
            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                (Text("Passphrase vergessen = Konto und Verlauf weg. ").bold().foregroundColor(.gefahr)
                    + Text("Die Passphrase verlässt nie dieses Gerät. Niemand kann sie zurücksetzen – auch wir nicht."))
                Toggle("Verstanden, ich bewahre die Passphrase sicher auf.", isOn: $modell.verstanden)
                    .accessibilityIdentifier("verstanden")
            }
            .warnkasten()
            AufbewahrungsHinweis()
            Fehlerzeile(text: modell.fehler)
                .id(Self.formularFehler)
            Button("Weiter") { modell.zurAbfrage() }
                .buttonStyle(.haupt).disabled(!modell.weiterMoeglich)
                .accessibilityIdentifier("weiter")
            Button("Zurück") { modell.schritt = .hinweise }.buttonStyle(.zweit)
        }
    }

    private var abfrage: some View {
        VStack(alignment: .leading, spacing: Tokens.Abstand.m) {
            Text("Hast du sie gespeichert?").abschnitt()
            Text("Beantworte die Fragen mit deiner gespeicherten Passphrase.")
            ForEach(modell.abfrage?.fragen ?? []) { f in
                Feld(titel: f.text) {
                    TextField("", text: Binding(
                        get: { modell.antworten[f.id] ?? "" },
                        set: { modell.antworten[f.id] = $0 }))
                        .passphraseEingabe()
                        .keyboardType(f.id < 0 ? .numberPad : .default)
                        .accessibilityIdentifier(f.id < 0 ? "antwort-zahl" : "antwort-\(f.id)")
                }
            }
            Fehlerzeile(text: modell.fehler)
            Text((try? AttributedString(markdown: "Mit dem Erstellen des Kontos stimmst du den [Nutzungsbedingungen](" + Adressen.nutzungsbedingungen + ") zu. Anstößige oder rechtswidrige Inhalte dulden wir nicht."))
                 ?? AttributedString("Mit dem Erstellen des Kontos stimmst du den Nutzungsbedingungen zu."))
                .font(.info).foregroundStyle(Color.leise)
                .accessibilityIdentifier("zustimmung")
            Button(modell.laeuft ? "Konto wird erstellt …" : "Prüfen und Konto erstellen") {
                Task {
                    if await modell.pruefenUndErstellen() { await app.entsperrt() }
                }
            }
            .buttonStyle(.haupt).disabled(modell.laeuft || !modell.abfrageVollstaendig)
            .accessibilityIdentifier("erstellen")
            Button("Passphrase noch einmal zeigen") { modell.zurueckZumFormular() }.buttonStyle(.zweit)
        }
    }
}

/// Bold lead-in + text (list item of „Gut zu wissen“).
struct Punkt: View {
    let titel: String
    let text: String
    init(_ titel: String, _ text: String) {
        self.titel = titel
        self.text = text
    }

    var body: some View {
        (Text(titel + " ").bold() + Text(text)).fixedSize(horizontal: false, vertical: true)
    }
}

/// The generated passphrase: 12 numbered words + the highlighted number.
struct PassphraseKarte: View {
    let vorschlag: Vorschlag
    var titel = "Deine Passphrase"
    var neuText = "Neuer Vorschlag"
    /// false inside a settings card (no card in a card).
    var alsKarte = true
    var neu: (() -> Void)?
    @State private var kopiert = false

    private var teile: [(text: String, nummer: Int?)] {
        var n = 0
        var zahlGesehen = false
        return vorschlag.text.split(separator: " ").map { t in
            if !zahlGesehen && String(t) == vorschlag.zahl {
                zahlGesehen = true
                return (String(t), nil)
            }
            n += 1
            return (String(t), n)
        }
    }

    var body: some View {
        if alsKarte { inhalt.karte() } else { inhalt }
    }

    private var inhalt: some View {
        VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
            Text(titel).font(.body.weight(.semibold))
            Text("Zufällig erzeugt: 12 Wörter und eine Zahl. Schreib sie genau so auf – mit Leerzeichen und in dieser Reihenfolge – auf Papier oder in einen Passwortmanager.")
                .font(.info).foregroundStyle(Color.leise)
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 130), alignment: .leading)], alignment: .leading,
                      spacing: Tokens.Abstand.xs) {
                // In passphrase order; words numbered 1–12 (as asked in the recall check), the
                // number at its random position, highlighted.
                ForEach(Array(teile.enumerated()), id: \.offset) { _, t in
                    HStack(spacing: 6) {
                        if let n = t.nummer {
                            Text("\(n).").font(.info.monospacedDigit()).foregroundStyle(Color.leise)
                            Text(t.text).font(.body.monospaced())
                        } else {
                            Text("Zahl").font(.info).foregroundStyle(Color.leise)
                            Text(t.text).font(.body.monospaced().bold())
                                .padding(.horizontal, 6)
                                .background(Color.akzent.opacity(0.15), in: RoundedRectangle(cornerRadius: 4))
                        }
                    }
                }
            }
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("passphrase")
            .accessibilityValue(vorschlag.text)
            // No text selection: the system copy menu would put it on the general pasteboard
            // without expiry and into Universal Clipboard (D-35).
            Text(vorschlag.text).font(.body.monospaced())
                .padding(.top, Tokens.Abstand.xs)
            // Side by side when both fit on one line each, otherwise stacked (iPhone SE).
            ViewThatFits(in: .horizontal) {
                HStack { passphraseKnoepfe }
                VStack(alignment: .leading) { passphraseKnoepfe }
            }
            if kopiert {
                Label("Kopiert.", systemImage: "checkmark").font(.info).foregroundStyle(Color.gut)
                    .accessibilityIdentifier("passphrase-kopiert")
            }
            Text("Wird nach 60 Sekunden aus der Zwischenablage gelöscht.")
                .font(.info).foregroundStyle(Color.leise)
        }
    }

    @ViewBuilder private var passphraseKnoepfe: some View {
        // Constant label: a changing label left a ghost of the old text during the press fade.
        Button("Kopieren") {
            Zwischenablage.geheimKopieren(vorschlag.text)
            kopiert = true
        }
        .buttonStyle(.zweit).fixedSize()
        .accessibilityIdentifier("passphrase-kopieren")
        if let neu {
            Button(neuText) { kopiert = false; neu() }.buttonStyle(.zweit).fixedSize()
                .accessibilityIdentifier("passphrase-erzeugen")
        }
    }
}

/// How to keep the passphrase (T05 notes, admin: „einfach irgendwo zb auf whatsapp aber ohne
/// kommentar speichern“) incl. the backup warning.
struct AufbewahrungsHinweis: View {
    var body: some View {
        VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
            Text("So bewahrst du sie auf").font(.kartentitel)
            Text("Am besten auf Papier an einem sicheren Ort oder in einem Passwortmanager.")
            Text("Es reicht auch, sie einfach irgendwo zu speichern, z. B. als Nachricht an dich selbst bei WhatsApp – aber ohne Kommentar, damit niemand erkennt, wofür sie gut ist.")
            Text("Achtung: Solche Chats und Notizen landen oft in Backups (iCloud, Google Drive). Wer an dein Backup kommt, findet dort auch die Passphrase. Allein reicht sie aber nicht: Deine Chats liegen nur auf deinem Gerät und nicht im Backup – wer die Passphrase hat, braucht zusätzlich dein Gerät.")
                .foregroundStyle(Color.leise)
        }
        .font(.info)
        .karte()
    }
}

extension Ton {
    var farbe: Color {
        switch self {
        case .leise: return .leise
        case .gut: return .gut
        case .schlecht: return .gefahr
        }
    }
}

/// Clipboard for secrets (D-35): only on this device (no Universal Clipboard / Handoff) and
/// removed by the system after 60 seconds.
enum Zwischenablage {
    static let frist: TimeInterval = 60

    static func geheimKopieren(_ text: String) {
        UIPasteboard.general.setItems([[UTType.utf8PlainText.identifier: text]], options: [
            .localOnly: true,
            .expirationDate: Date().addingTimeInterval(frist),
        ])
    }
}
