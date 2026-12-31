import ChatLogik
import Klient
import SwiftUI

/// Contacts hub (port of Kontakte.svelte).
struct KontakteAnsicht: View {
    @Environment(AppModell.self) private var app
    @State var modell: KontakteModell

    var body: some View {
        Blatt {
            if let t = modell.anfragenText {
                NavigationLink(value: Ziel.anfragen) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(t).font(.kartentitel)
                        Text("Ansehen und annehmen oder ablehnen").font(.info).foregroundStyle(Color.leise)
                    }
                    .karte()
                }
                .buttonStyle(.plain)
            }
            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                Text("Kontakt hinzufügen").font(.kartentitel)
                NavigationLink("Persönlich (QR)", value: Ziel.kontaktQr).buttonStyle(.haupt)
                NavigationLink("Per Benutzername", value: Ziel.kontaktName).buttonStyle(.zweit)
                    .accessibilityIdentifier("per-name")
                NavigationLink("Per Einladungscode", value: Ziel.kontaktCode("")).buttonStyle(.zweit)
                    .accessibilityIdentifier("per-code")
            }
            .karte()
            if !modell.kontakte.isEmpty {
                Feld(titel: "Kontakte durchsuchen", info: "Die Suche läuft nur auf diesem Gerät.") {
                    TextField("Name", text: $modell.suche).textInputAutocapitalization(.never).autocorrectionDisabled()
                }
            }
            if !modell.geladen {
                Geruest(art: .zeilen)
            } else if modell.sichtbar.isEmpty {
                Text(modell.kontakte.isEmpty ? "Noch keine Kontakte." : "Kein Kontakt passt zur Suche.")
                    .foregroundStyle(Color.leise)
            }
            ForEach(modell.sichtbar, id: \.gruppe) { k in
                NavigationLink(value: Ziel.kontakt(k.gruppe)) {
                    HStack {
                        Text(k.name).font(.body.weight(.semibold))
                        Spacer()
                        ZustandMarke(z: k.zustand)
                        if k.neuesGeraet { Marke(text: "Neues Gerät", ton: .gefahr) }
                    }
                    .padding(.vertical, 6)
                }
                .buttonStyle(.plain)
                // Listed contacts = who a screenshot of this screen concerns (AE-20).
                .onAppear { app.sicht.zeileSichtbar(gruppe: k.gruppe, liste: "Kontaktliste") }
                .onDisappear { app.sicht.zeileWeg(gruppe: k.gruppe) }
                Divider().overlay(Color.rand)
            }
        }
        .navigationTitle("Kontakte")
        .accessibilityIdentifier("kontakte")
        .refreshable { await modell.laden() }
        .task { await modell.laden() }
        .onChange(of: app.kontakteStand) { _, _ in Task { await modell.laden() } }
    }
}

struct ZustandMarke: View {
    let z: Kontaktzustand
    var body: some View {
        Marke(text: Texte.zustand(z), ton: z == .verifiziert ? .gut : (z == .schluesselGeaendert ? .gefahr : .neutral))
    }
}

/// Contact detail: device type, key change, safety number, report/block, delete.
struct KontaktDetail: View {
    @Environment(\.dismiss) private var zurueck
    @State var modell: KontakteModell
    let gruppe: String
    @State private var stufe: Geraetestufe?
    @State private var fehler: String?
    @State private var loeschenFragen = false
    @State private var blockierenFragen = false

    var body: some View {
        Blatt {
            if let k = modell.kontakt(gruppe) {
                Text(k.name).titel()
                HStack(spacing: 6) {
                    ZustandMarke(z: k.zustand)
                    if let stufe { GeraetestufeMarke(stufe: stufe) }
                    Text(k.geraete == 1 ? "1 Gerät" : "\(k.geraete) Geräte").font(.info).foregroundStyle(Color.leise)
                }
                if k.neuesGeraet { NeuesGeraetHinweis(name: k.name, gruppe: k.gruppe) }
                if k.zustand == .schluesselGeaendert {
                    VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                        Text("Schlüssel geändert").font(.kartentitel)
                        Text("Die Schlüssel von \(k.name) haben sich geändert – etwa durch ein neues Gerät oder eine Neuinstallation, im schlimmsten Fall durch einen Angriff. Der Chat ist pausiert, bis du die Änderung bestätigst.")
                        Button("Bestätigen") {
                            Task { fehler = await modell.aktion { _ = try await $0.schluesselwechselBestaetigen(gruppe: gruppe) } }
                        }
                        .buttonStyle(.haupt)
                    }
                    .warnkasten()
                }
                NavigationLink("Chat öffnen", value: Ziel.chat(gruppe)).buttonStyle(.zweit)
                StummKarte(modell: Stummschaltung(klient: modell.klient, gruppe: gruppe), text: Benachrichtigungstexte.stummText)
                QuittungKarte(modell: Chatquittungen(klient: modell.klient, gruppe: gruppe), text: Quittungstexte.einzeln)
                SicherheitsnummerKarte(modell: SicherheitsnummerModell(klient: modell.klient, gruppe: gruppe, name: k.name),
                                         zustand: k.zustand) { Task { await modell.laden() } }
                VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                    Text("Melden oder blockieren").font(.kartentitel)
                    Text("Wenn \(k.name) dich belästigt oder dir Spam schickt: Mit „Melden“ schickst du ausgewählte Nachrichten verschlüsselt an den Betreiber. „Blockieren“ löscht den Chat; Kontaktanfragen von \(k.name) werden danach unbemerkt verworfen.")
                        .font(.info)
                    HStack {
                        NavigationLink("Melden", value: Ziel.melden(gruppe)).buttonStyle(.zweit)
                        Button("Kontakt blockieren") { blockierenFragen = true }.buttonStyle(.gefahr)
                    }
                }
                .karte()
                VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                    Text("Kontakt löschen").font(.kartentitel)
                    Text("Der gemeinsame Chat wird auf dem Server und auf diesem Gerät entfernt. \(k.name) kann dir danach nicht mehr schreiben, bis ihr euch neu hinzufügt.")
                        .font(.info)
                    Button("Kontakt löschen") { loeschenFragen = true }.buttonStyle(.gefahr)
                }
                .karte()
                Fehlerzeile(text: fehler)
            } else if modell.geladen {
                Text("Dieser Kontakt ist nicht mehr vorhanden.").foregroundStyle(Color.leise)
            } else {
                Geruest(art: .karten)
            }
        }
        .navigationBarTitleDisplayMode(.inline)
        .task {
            await modell.laden()
            if let k = modell.kontakt(gruppe) { stufe = await modell.stufe(k.name) }
        }
        .confirmationDialog("Kontakt endgültig löschen?", isPresented: $loeschenFragen, titleVisibility: .visible) {
            Button("Endgültig löschen", role: .destructive) {
                Task {
                    fehler = await modell.aktion({ try await $0.kontaktLoeschen(gruppe: gruppe) },
                                                sonst: "Der Kontakt konnte nicht gelöscht werden.")
                    if fehler == nil { zurueck() }
                }
            }
            Button("Abbrechen", role: .cancel) {}
        }
        .confirmationDialog("Kontakt endgültig blockieren?", isPresented: $blockierenFragen, titleVisibility: .visible) {
            Button("Endgültig blockieren", role: .destructive) {
                Task {
                    fehler = await modell.aktion({ try await $0.kontaktBlockieren(gruppe: gruppe) },
                                                sonst: "Das hat nicht geklappt. Bitte versuche es noch einmal.")
                    if fehler == nil { zurueck() }
                }
            }
            Button("Abbrechen", role: .cancel) {}
        }
    }
}

/// Safety number card (port of Sicherheitsnummer.svelte).
struct SicherheitsnummerKarte: View {
    @State var modell: SicherheitsnummerModell
    let zustand: Kontaktzustand
    var geaendert: () -> Void
    @State private var scannen = false

    var body: some View {
        VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
            Text("Sicherheitsnummer").abschnitt()
            Text("Vergleicht diese Nummer auf beiden Geräten – persönlich oder über einen anderen sicheren Weg. Stimmt sie überein, spricht niemand dazwischen.")
                .font(.info)
            if zustand == .schluesselGeaendert {
                Text("Die Schlüssel von \(modell.name) haben sich geändert. Bestätige die Änderung, bevor du neu verifizierst.")
                    .font(.info).foregroundStyle(Color.gefahr)
            } else if let a = modell.ansicht {
                LazyVGrid(columns: Array(repeating: GridItem(.flexible()), count: 4), spacing: 6) {
                    ForEach(Array(a.bloecke.enumerated()), id: \.offset) { _, b in
                        Text(b).font(.body.monospacedDigit())
                    }
                }
                .accessibilityElement(children: .combine)
                .accessibilityLabel("Sicherheitsnummer")
                QrCodeBild(text: a.qr, beschriftung: "QR-Code der Sicherheitsnummer").frame(maxWidth: .infinity)
                Text("QR-Code des Kontakts scannen").font(.kartentitel)
                if scannen {
                    QrScanner { text, quelle in
                        Task {
                            if await modell.gescannt(text, ausFoto: quelle == .foto) {
                                scannen = false
                                geaendert()
                            }
                        }
                        return false
                    }
                } else {
                    Button("Scannen") { scannen = true }.buttonStyle(.zweit)
                }
                if zustand != .verifiziert {
                    Button("Als verifiziert markieren") {
                        Task { if await modell.alsVerifiziert() { geaendert() } }
                    }
                    .buttonStyle(.zweit)
                }
            } else if modell.fehler == nil {
                Geruest(art: .zeilen, anzahl: 2)
            }
            if let m = modell.meldung { Text(m).font(.info).foregroundStyle(Color.gut) }
            Fehlerzeile(text: modell.fehler)
        }
        .karte()
        .task { await modell.laden() }
    }
}

/// Scanner of both ways to add a contact: reads personal QR codes and invitations (FE-16).
private struct KontaktScanner: View {
    let modell: KontaktHinzufuegen

    var body: some View {
        QrScanner { text, quelle in
            Task { _ = await modell.gescannt(text, ausFoto: quelle == .foto) }
            return true
        }
        if modell.laeuft { Text("Bitte warten …").font(.info).foregroundStyle(Color.leise) }
    }
}

/// In person by QR (port of KontaktQr.svelte).
struct KontaktQrAnsicht: View {
    @Environment(AppModell.self) private var app
    @State var modell: KontaktHinzufuegen

    var body: some View {
        Blatt {
            Text("Persönlich hinzufügen").titel()
            Text("Trefft ihr euch, scannt eine Person den QR-Code der anderen. Danach seid ihr gegenseitig verifiziert.")
            // Scanner first: below the own QR code it was off the screen (FE-16).
            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                Text("Code deines Kontakts").font(.kartentitel)
                KontaktScanner(modell: modell)
                if let m = modell.meldung { Text(m).foregroundStyle(Color.gut).accessibilityIdentifier("meldung") }
                Fehlerzeile(text: modell.fehler)
            }
            .karte()
            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                Text("Mein QR-Code").font(.kartentitel)
                Text("Lass diesen Code von deinem Kontakt scannen. Er gilt 15 Minuten und nur einmal.").font(.info)
                if let qr = modell.eigenerQr {
                    QrCodeBild(text: qr, beschriftung: "Mein Kontakt-QR-Code").frame(maxWidth: .infinity)
                    Text("Gültig bis \(Zeit.uhr(modell.qrGueltigBis)) Uhr.").font(.info).foregroundStyle(Color.leise)
                }
                Button("Neuen Code anzeigen") { Task { await modell.qrErzeugen() } }.buttonStyle(.zweit)
            }
            .karte()
        }
        .navigationBarTitleDisplayMode(.inline)
        .task { await modell.qrErzeugen() }
    }
}

/// By username (port of KontaktName.svelte).
struct KontaktNameAnsicht: View {
    @State var modell: KontaktHinzufuegen
    @State private var name = ""

    var body: some View {
        Blatt {
            Text("Per Benutzername").titel()
            Text("Gib den genauen Benutzernamen ein. Es gibt keine Suche – dein Kontakt bekommt eine Anfrage und kann sie annehmen oder ablehnen.")
            Feld(titel: "Benutzername") {
                TextField("", text: $name).textInputAutocapitalization(.never).autocorrectionDisabled()
                    .onChange(of: name) { _, n in if n.count > 32 { name = String(n.prefix(32)) } }
            }
            Button(modell.laeuft ? "Wird gesendet …" : "Anfrage senden") { Task { await modell.perName(name) } }
                .buttonStyle(.haupt).disabled(modell.laeuft || name.trimmingCharacters(in: .whitespaces).isEmpty)
            if let m = modell.meldung { Text(m).foregroundStyle(Color.gut) }
            Fehlerzeile(text: modell.fehler)
        }
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// By contact code (port of KontaktCode.svelte).
struct KontaktCodeAnsicht: View {
    @State var modell: KontaktHinzufuegen
    @State var eingabe = ""
    @State private var kopiert: String?
    /// The last action was creating a code: its error belongs in the lower card.
    @State private var erstellt = false

    var body: some View {
        Blatt {
            Text("Per Einladungscode").titel()
            Text("Ein Kontaktcode gilt 24 Stunden und nur einmal. Wer ihn einlöst, wird auf beiden Seiten als Kontakt eingetragen.")
            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                Text("Code einlösen").font(.kartentitel)
                Feld(titel: "Kontaktcode") {
                    TextField("xxxx-xxxx-xxxx-xxxx-xxxx-xxxx-xxxx-xxxx", text: $eingabe)
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                        .accessibilityIdentifier("kontaktcode")
                }
                Button(modell.laeuft ? "Wird eingelöst …" : "Einlösen") {
                    erstellt = false
                    Task { _ = await modell.codeEinloesen(eingabe) }
                }
                .buttonStyle(.haupt).disabled(modell.laeuft || eingabe.isEmpty)
                .accessibilityIdentifier("einloesen")
                KontaktScanner(modell: modell)
                if !erstellt {
                    if let m = modell.meldung { Text(m).foregroundStyle(Color.gut).accessibilityIdentifier("meldung") }
                    Fehlerzeile(text: modell.fehler)
                }
            }
            .karte()
            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                Text("Eigenen Code erstellen").font(.kartentitel)
                Text("Schick den Code oder Link an die Person, die du hinzufügen möchtest.").font(.info)
                if let code = modell.code, let link = modell.codeLink {
                    QrCodeBild(text: link, beschriftung: "QR-Code des Kontakt-Links").frame(maxWidth: .infinity)
                    Text(code).font(.body.monospaced()).textSelection(.enabled).accessibilityLabel("Kontaktcode")
                    if let bis = modell.codeGueltigBis {
                        Text("Gültig bis \(Zeit.wochentagUhr(bis)) Uhr.").font(.info).foregroundStyle(Color.leise)
                    }
                    HStack {
                        Button("Code kopieren") { UIPasteboard.general.string = code; kopiert = "Code kopiert." }
                            .buttonStyle(.zweit)
                        ShareLink("Teilen", item: URL(string: link)!, message: Text("Mein Kontaktcode: \(code)"))
                            .buttonStyle(.zweit)
                    }
                    if let kopiert { Text(kopiert).font(.info).foregroundStyle(Color.gut) }
                }
                Button(modell.laeuft ? "Wird erstellt …" : (modell.code == nil ? "Code erstellen" : "Neuen Code erstellen")) {
                    erstellt = true
                    Task { await modell.codeErstellen() }
                }
                .buttonStyle(.zweit).disabled(modell.laeuft)
                if erstellt { Fehlerzeile(text: modell.fehler) }
            }
            .karte()
        }
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// Incoming requests (port of Anfragen.svelte).
struct AnfragenAnsicht: View {
    @Environment(AppModell.self) private var app
    @State var liste: KontakteModell
    @State var modell: KontaktHinzufuegen

    var body: some View {
        Blatt {
            Text("Kontaktanfragen").titel()
            Text("Diese Personen möchten mit dir schreiben. Wer abgelehnt wird, erfährt davon nichts.")
            if let m = modell.meldung { Text(m).foregroundStyle(Color.gut) }
            Fehlerzeile(text: modell.fehler)
            if !liste.geladen {
                Geruest(art: .karten, anzahl: 2)
            } else if liste.anfragen.isEmpty {
                Text("Keine offenen Anfragen.").foregroundStyle(Color.leise).karte()
            }
            ForEach(liste.anfragen, id: \.gruppe) { a in
                VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                    Text(a.name).font(.kartentitel)
                    Text("Eingegangen am \(Zeit.tagMonat(ms: a.eingegangenMs))").font(.info).foregroundStyle(Color.leise)
                    HStack {
                        Button("Annehmen") { Task { await modell.annehmen(a); await liste.laden() } }.buttonStyle(.haupt)
                        Button("Ablehnen") { Task { await modell.ablehnen(a); await liste.laden() } }.buttonStyle(.zweit)
                    }
                    .disabled(modell.laeuft)
                }
                .karte()
            }
        }
        .navigationBarTitleDisplayMode(.inline)
        .task { await liste.laden() }
        .onChange(of: app.kontakteStand) { _, _ in Task { await liste.laden() } }
    }
}
