import ChatLogik
import Klient
import SwiftUI

/// Emergency passphrase (BA-19 T07).
struct NotfallAnsicht: View {
    @State var modell: SicherheitsEinstellungen
    @State private var passphrase = ""

    var body: some View {
        Blatt {
            Text("Notfall-Passphrase").titel()
            Text("Wirst du gezwungen, den Chat zu entsperren, gib statt deiner Passphrase die Notfall-Passphrase ein. Die App öffnet sich dann scheinbar normal, zeigt aber keine Chats und keine Kontakte – und löscht im Hintergrund alles auf diesem Gerät und meldet es vom Konto ab.")
            Text("Ehrlich gesagt: Wer genau hinsieht, merkt, dass etwas fehlt. Die Notfall-Passphrase schützt deine Chats, nicht unbedingt dich.")
                .font(.info).foregroundStyle(Color.leise)
            if !modell.geladen {
                Geruest(art: .zeilen, anzahl: 1)
            } else if modell.notfall {
                Marke(text: "Eingerichtet", ton: .gut)
                Button("Notfall-Passphrase entfernen") { Task { await modell.notfallEntfernen() } }
                    .buttonStyle(.zweit).disabled(modell.laeuft)
            }
            Feld(titel: "Deine Passphrase", info: "Zur Bestätigung.") {
                SecureField("", text: $passphrase).passphraseEingabe().textContentType(.password)
            }
            PassphraseWahlAnsicht(
                wahl: $modell.neueNotfall, titel: modell.notfall ? "Neue Notfall-Passphrase" : "Notfall-Passphrase",
                knopf: "Notfall-Passphrase speichern", laeuftText: "Wird gespeichert …", tag: "notfall-speichern",
                laeuft: modell.laeuft, aktiv: !passphrase.isEmpty, fehler: modell.fehler
            ) {
                if await modell.notfallSetzen(passphrase: passphrase) { passphrase = "" }
            }
            if let m = modell.meldung { Text(m).foregroundStyle(Color.gut) }
        }
        .navigationBarTitleDisplayMode(.inline)
        .task { await modell.laden() }
    }
}

/// Static security page (port of Sicherheit.svelte).
struct SicherheitAnsicht: View {
    @Environment(Geraeteeinstellungen.self) private var geraet

    var body: some View {
        Blatt {
            Text("Sicherheit").titel()
            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                Text("Dieses Gerät").font(.kartentitel)
                if geraet.verdacht {
                    Text(Geraetewarnung.befund).warnkasten().accessibilityIdentifier("geraet-verdacht")
                } else {
                    Text(Geraetewarnung.ohneBefund)
                }
                Text(Geraetewarnung.grundsatz).foregroundStyle(Color.leise)
            }
            .karte()
            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                Text("KI-gestützte Sicherheitsprüfung, kein professionelles Audit").font(.kartentitel)
                Text("Vor dem Start hat ein Team aus KI-Agenten das System anhand eines schriftlichen Bedrohungsmodells geprüft. Gefundene Schwachstellen wurden behoben oder mit Begründung als Restrisiko festgehalten.")
                Text("Ein unabhängiges, professionelles Audit hat nicht stattgefunden.").foregroundStyle(Color.leise)
            }
            .karte()
            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                Text("So wird geschützt").font(.kartentitel)
                ForEach([
                    "Ende-zu-Ende-Verschlüsselung mit dem Standardprotokoll MLS (RFC 9420); nur eure Geräte können Nachrichten lesen.",
                    "Schlüsselaustausch hybrid aus X25519 und ML-KEM-768, damit spätere Quantencomputer mitgeschnittene Nachrichten nicht entschlüsseln können.",
                    "Konten und Geräte sind zusätzlich mit ML-DSA-65 unterschrieben. Die Signaturen einzelner Nachrichten sind vorerst klassisch (Ed25519).",
                    "Mit der Sicherheitsnummer oder dem QR-Code prüfst du, dass du wirklich mit deinem Kontakt schreibst.",
                    "Die Verbindung läuft immer über Tor; der Server sieht nicht, von welcher IP-Adresse du kommst.",
                ], id: \.self) { Text("• " + $0) }
            }
            .karte()
            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                Text("Nur auf diesem Gerät").font(.kartentitel)
                Text(Speicherort.backupText)
                Text("Mitteilungen zeigen nur „Neue Nachricht“ – ohne Absender, Chatnamen oder Inhalt, auch nicht auf dem Sperrbildschirm.")
            }
            .karte()
            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                Text("Was der Server sieht").font(.kartentitel)
                Text("Der Server kann Nachrichten und Dateien nicht lesen. Er sieht aber Benutzernamen, wann und wie viel übertragen wird und welches Gerät welche Postfächer abruft.")
            }
            .karte()
        }
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// Security cards of the settings: screen protection, unsafe device, failed attempts,
/// self-destruct default and changing the passphrase.
struct SicherheitsKarten: View {
    @Environment(Geraeteeinstellungen.self) private var geraet
    let modell: SicherheitsEinstellungen
    @State private var alt = ""
    /// Unsaved Löschdauer choice (AE-20: save explicitly, with spinner and confirmation).
    @State private var regelEntwurf: Regel?
    @State private var regelSpeichert = false
    @State private var regelGespeichert = false

    var body: some View {
        bildschutzKarte
        unsicherKarte
        Einstellungskarte("Notfall-Passphrase", modell.notfall
              ? "Eingerichtet. Wer den Chat damit öffnet, sieht leere Listen – im Hintergrund wird alles gelöscht."
              : "Eine zweite Passphrase, die alles auf diesem Gerät löscht, wenn du zum Entsperren gezwungen wirst.") {
            NavigationLink("Notfall-Passphrase einstellen", value: Ziel.notfall).buttonStyle(.zweit)
        }
        if modell.geladen {
            quittungen
            fehlversuche
            selbstloeschung
        } else {
            Geruest(art: .karten)
        }
        passphrase
    }

    /// Read receipts and typing for all chats (AE-23), with the group hint (AU-41).
    @ViewBuilder private var quittungen: some View {
        VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
            if let quittungen = modell.quittungen {
                Toggle(isOn: Binding(get: { quittungen }, set: { an in Task { await modell.quittungenSetzen(an) } })) {
                    Label(Quittungstexte.titel, systemImage: "checkmark.message")
                }
                .font(.kartentitel).disabled(modell.laeuft).accessibilityIdentifier("lesebestaetigungen")
            } else {
                Label(Quittungstexte.titel, systemImage: "checkmark.message").font(.kartentitel)
                Fehlerzeile(text: modell.quittungenFehler)
                Button("Erneut versuchen") { Task { await modell.quittungenLaden() } }
                    .buttonStyle(.zweit).disabled(modell.quittungenLaedt)
                    .accessibilityIdentifier("lesebestaetigungen-laden")
            }
            Text(Quittungstexte.global).font(.info).foregroundStyle(Color.leise)
            Text(Quittungstexte.einzeln).font(.info).foregroundStyle(Color.leise)
            Text(Quittungstexte.gruppe).font(.info).foregroundStyle(Color.leise)
        }
        .karte()
    }

    @ViewBuilder private var bildschutzKarte: some View {
        VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
            Label("Bildschirmschutz ist immer an", systemImage: "eye.slash")
                .font(.kartentitel).accessibilityIdentifier("bildschutz")
            Text("Auf Bildschirmfotos, Bildschirmaufnahmen und beim Teilen des Bildschirms sind deine Chats nicht zu sehen. In der App-Übersicht werden sie verdeckt. Ein Foto mit einem anderen Gerät lässt sich nicht verhindern.")
                .font(.info).foregroundStyle(Color.leise)
        }
        .karte()
    }

    @ViewBuilder private var unsicherKarte: some View {
        VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
            Toggle(Geraetewarnung.einstellung, isOn: Binding(get: { geraet.unsicher == .sperren },
                                                             set: { geraet.unsicher = $0 ? .sperren : .warnen }))
                .font(.kartentitel).accessibilityIdentifier("unsicher-sperren")
            Text(Geraetewarnung.einstellungText).font(.info).foregroundStyle(Color.leise)
            Text(Geraetewarnung.grundsatz).font(.info).foregroundStyle(Color.leise)
        }
        .karte()
    }

    @ViewBuilder private var fehlversuche: some View {
        Einstellungskarte("Nach Fehlversuchen löschen", "Wird die Passphrase zu oft falsch eingegeben, löscht die App alle Daten auf diesem Gerät. Nach 4 Fehlversuchen musst du ohnehin immer länger warten.") {
            Picker("Löschen", selection: Binding(get: { modell.versuche?.loeschenNach },
                                                 set: { n in Task { await modell.loeschenNachSetzen(n) } })) {
                ForEach(SicherheitsEinstellungen.loeschenNach, id: \.1) { Text($0.1).tag($0.0) }
            }
            .pickerStyle(.menu)
            Text("Achtung: Ohne zweites Gerät sind Chats und Kontakte danach endgültig weg.").font(.info)
        }
    }

    @ViewBuilder private var selbstloeschung: some View {
        if let gespeichert = modell.einstellungen?.selbstloeschen {
            let r = regelEntwurf ?? gespeichert
            let geaendert = r.nachAnsehen != gespeichert.nachAnsehen || r.ungesehen != gespeichert.ungesehen
            Einstellungskarte("Selbstlöschung", "Standard für alle Chats ohne eigene Einstellung. Im Chat kannst du für euch beide etwas anderes festlegen.") {
                Picker("Nach dem Lesen löschen nach", selection: Binding(get: { r.nachAnsehen }, set: { w in
                    regelEntwurf = Regel(nachAnsehen: w, ungesehen: r.ungesehen)
                    regelGespeichert = false
                })) {
                    ForEach(Texte.wahl(regelWahlNachAnsehen(), aktuell: r.nachAnsehen), id: \.self) { Text(dauerText(ms: $0)).tag($0) }
                }
                .disabled(regelSpeichert)
                Picker("Ungelesen löschen nach", selection: Binding(get: { r.ungesehen }, set: { w in
                    regelEntwurf = Regel(nachAnsehen: r.nachAnsehen, ungesehen: w)
                    regelGespeichert = false
                })) {
                    ForEach(Texte.wahl(regelWahlUngesehen(), aktuell: r.ungesehen), id: \.self) { Text(dauerText(ms: $0)).tag($0) }
                }
                .disabled(regelSpeichert)
                if geaendert && !regelSpeichert {
                    Text("Ungespeicherte Änderungen – speichern oder verwerfen?").font(.info).foregroundStyle(Color.gefahr)
                        .accessibilityIdentifier("regel-ungespeichert")
                }
                Button {
                    Task {
                        regelSpeichert = true
                        if await modell.selbstloeschenSetzen(r) {
                            regelEntwurf = nil
                            regelGespeichert = true
                        }
                        regelSpeichert = false
                    }
                } label: {
                    HStack(spacing: Tokens.Abstand.s) {
                        if regelSpeichert { ProgressView() }
                        Text(regelSpeichert ? "Wird gespeichert …" : "Speichern")
                    }
                }
                .buttonStyle(.haupt).disabled(!geaendert || regelSpeichert)
                .accessibilityIdentifier("standardregel-speichern")
                if geaendert && !regelSpeichert {
                    Button("Verwerfen") { regelEntwurf = nil }.buttonStyle(.zweit)
                }
                if regelGespeichert {
                    Label("Gespeichert", systemImage: "checkmark.circle.fill").foregroundStyle(Color.gut)
                        .accessibilityIdentifier("standardregel-gespeichert")
                }
            }
        }
    }

    @ViewBuilder private var passphrase: some View {
        Einstellungskarte("Passphrase ändern", "Die Passphrase schützt nur dieses Gerät. Die neue wird zufällig erzeugt – erzeuge so oft neu, bis sie dir gefällt.") {
            Feld(titel: "Bisherige Passphrase") {
                SecureField("", text: $alt).passphraseEingabe().textContentType(.password)
                    .accessibilityIdentifier("passphrase-alt")
            }
            PassphraseWahlAnsicht(
                wahl: Bindable(modell).neuePassphrase, titel: "Neue Passphrase",
                knopf: "Passphrase ändern", laeuftText: "Wird geändert …", tag: "passphrase-aendern",
                laeuft: modell.laeuft, aktiv: !alt.isEmpty, fehler: modell.fehler
            ) {
                if await modell.passphraseAendern(alt: alt) { alt = "" }
            }
        }
    }
}

/// Generated new passphrase (AE-19): word grid, „Neue Wörter erzeugen“ (unlimited), copy, then the
/// recall questions as in registration and the save button. No free-text input.
struct PassphraseWahlAnsicht: View {
    @Binding var wahl: PassphraseWahl
    let titel: String
    let knopf: String
    let laeuftText: String
    let tag: String
    let laeuft: Bool
    /// Further condition for saving (old passphrase entered).
    let aktiv: Bool
    let fehler: String?
    let speichern: () async -> Void

    var body: some View {
        if let abfrage = wahl.abfrage {
            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                Text("Hast du sie gespeichert?").font(.body.weight(.semibold))
                Text("Beantworte die Fragen mit der gespeicherten neuen Passphrase.").font(.info).foregroundStyle(Color.leise)
                ForEach(abfrage.fragen) { f in
                    Feld(titel: f.text) {
                        TextField("", text: Binding(get: { wahl.antworten[f.id] ?? "" }, set: { wahl.antworten[f.id] = $0 }))
                            .passphraseEingabe()
                            .keyboardType(f.id < 0 ? .numberPad : .default)
                            .accessibilityIdentifier(f.id < 0 ? "passphrase-abfrage-zahl" : "passphrase-abfrage-\(f.id)")
                    }
                }
                Fehlerzeile(text: fehler)
                Button(laeuft ? laeuftText : knopf) { Task { await speichern() } }
                    .buttonStyle(.haupt)
                    .disabled(laeuft || !aktiv || !wahl.abfrageVollstaendig)
                    .accessibilityIdentifier(tag)
                Button("Wörter noch einmal zeigen") { wahl.zurueck() }.buttonStyle(.zweit)
                    .accessibilityIdentifier("passphrase-zeigen")
            }
        } else {
            PassphraseKarte(vorschlag: wahl.vorschlag, titel: titel, neuText: "Neue Wörter erzeugen", alsKarte: false) {
                wahl.neuErzeugen()
            }
            Fehlerzeile(text: fehler)
            Button("Weiter") { wahl.zurAbfrage() }.buttonStyle(.zweit)
                .accessibilityIdentifier("passphrase-weiter")
        }
    }
}
