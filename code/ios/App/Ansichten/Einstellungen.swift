import ChatLogik
import Klient
import SwiftUI

/// Settings (port of Einstellungen.svelte, plus Tor, emergency passphrase, wipe, blocked).
struct EinstellungenAnsicht: View {
    @Environment(AppModell.self) private var app
    @Environment(Geraeteeinstellungen.self) private var geraet
    @State private var modell: SicherheitsEinstellungen
    @State private var kopiert: String?
    @State private var alt = ""
    @State private var neu = ""
    @State private var neu2 = ""
    @State private var loeschenOffen = false
    @State private var loeschName = ""

    init(klient: Klient) { _modell = State(initialValue: SicherheitsEinstellungen(klient: klient)) }

    var body: some View {
        Blatt {
            VStack(alignment: .leading, spacing: 4) {
                Text("Benutzername").font(.kartentitel)
                Text(modell.name).font(.title3.weight(.semibold)).accessibilityIdentifier("eigener-name")
                Text("Unter diesem Namen finden dich deine Kontakte. Er lässt sich nicht ändern.").font(.info).foregroundStyle(Color.leise)
            }
            .karte()

            Text("Geräte").abschnitt()
            karte("Meine Geräte", "Nutze dein Konto auf mehreren Geräten. Kontakte, Gruppen und Einstellungen bleiben überall gleich.") {
                NavigationLink("Geräte verwalten", value: Ziel.geraete).buttonStyle(.zweit)
            }

            Text("Einladungen").abschnitt()
            einladungen

            Text("Sicherheit").abschnitt()
            karte("Entsperren", "\(Geraeteschluessel.biometrieName), Passkey, Passphrase und automatisches Sperren.") {
                NavigationLink("Entsperren einstellen", value: Ziel.entsperren).buttonStyle(.zweit)
            }
            torKarte
            bildschutzKarte
            unsicherKarte
            karte("Notfall-Passphrase", modell.notfall
                  ? "Eingerichtet. Wer den Chat damit öffnet, sieht leere Listen – im Hintergrund wird alles gelöscht."
                  : "Eine zweite Passphrase, die alles auf diesem Gerät löscht, wenn du zum Entsperren gezwungen wirst.") {
                NavigationLink("Notfall-Passphrase einstellen", value: Ziel.notfall).buttonStyle(.zweit)
            }
            fehlversuche
            selbstloeschung
            passphrase
            karte("Sicherheitsprüfung", "KI-gestützte Sicherheitsprüfung, kein professionelles Audit.") {
                NavigationLink("Mehr zur Sicherheit", value: Ziel.sicherheit).buttonStyle(.zweit)
            }
            karte("Rechtliches", "Was der Server speichert, welche Dienstleister beteiligt sind, wie du alles löschst und welche Regeln im Chat gelten.") {
                HStack {
                    Link("Datenschutzerklärung", destination: URL(string: Adressen.datenschutz)!).buttonStyle(.zweit)
                    Link("Impressum", destination: URL(string: Adressen.impressum)!).buttonStyle(.zweit)
                }
                Link("Nutzungsbedingungen", destination: URL(string: Adressen.nutzungsbedingungen)!).buttonStyle(.zweit)
            }
            karte("Hilfe und Kontakt", "Fragen, Fehler oder Missbrauch melden: Schreib uns eine E-Mail. Nachrichten aus Chats meldest du direkt im Chat über „Melden“.") {
                Link("E-Mail an den Support", destination: URL(string: Adressen.support)!).buttonStyle(.zweit)
                    .accessibilityIdentifier("support")
            }
            if !modell.blockierte.isEmpty {
                karte("Blockiert", "Kontaktanfragen dieser Konten werden verworfen. Nach dem Freigeben könnt ihr euch wieder hinzufügen.") {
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
            kontoLoeschen
            if let m = modell.meldung { Text(m).foregroundStyle(Color.gut) }
            Fehlerzeile(text: modell.fehler)
            Text("Sicherer Chat \(Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "") · Kern \(kernVersion())")
                .font(.footnote).foregroundStyle(Color.leise)
            Button("Jetzt sperren") { Task { await app.sperren() } }.buttonStyle(.zweit)
        }
        .navigationTitle("Einstellungen")
        .task {
            await modell.laden()
            await modell.einladungenLaden()
        }
    }

    private func karte<Inhalt: View>(_ titel: String, _ text: String, @ViewBuilder _ inhalt: () -> Inhalt) -> some View {
        VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
            Text(titel).font(.kartentitel)
            Text(text).font(.info).foregroundStyle(Color.leise)
            inhalt()
        }
        .karte()
    }

    @ViewBuilder private var einladungen: some View {
        karte("Einladung erstellen", "Mit einem Einladungscode kann sich jemand neu registrieren. Er gilt 7 Tage und nur einmal.") {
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
        if let l = modell.einladungen, !l.einladungen.isEmpty {
            karte("Offene Einladungen", "\(l.einladungen.count) von \(l.max) offen. Eine zurückgezogene Einladung kann niemand mehr nutzen.") {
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

    @ViewBuilder private var torKarte: some View {
        let t = torTexte()
        VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
            Toggle(t.einstellung, isOn: Binding(get: { modell.tor }, set: { an in Task { await modell.torSetzen(an) } }))
                .font(.kartentitel).disabled(modell.laeuft).accessibilityIdentifier("tor")
            Text(t.erklaerung).font(.info).foregroundStyle(Color.leise)
            Text(t.pushHinweis).font(.info).foregroundStyle(Color.leise)
            if let s = app.tor, modell.tor { Text(s.text).font(.footnote).foregroundStyle(Color.leise) }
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
        karte("Nach Fehlversuchen löschen", "Wird die Passphrase zu oft falsch eingegeben, löscht die App alle Daten auf diesem Gerät. Nach 4 Fehlversuchen musst du ohnehin immer länger warten.") {
            Picker("Löschen", selection: Binding(get: { modell.versuche?.loeschenNach },
                                                 set: { n in Task { await modell.loeschenNachSetzen(n) } })) {
                ForEach(SicherheitsEinstellungen.loeschenNach, id: \.1) { Text($0.1).tag($0.0) }
            }
            .pickerStyle(.menu)
            Text("Achtung: Ohne zweites Gerät sind Chats und Kontakte danach endgültig weg.").font(.info)
        }
    }

    @ViewBuilder private var selbstloeschung: some View {
        if let r = modell.einstellungen?.selbstloeschen {
            karte("Selbstlöschung", "Standard für alle Chats ohne eigene Einstellung. Im Chat kannst du für euch beide etwas anderes festlegen.") {
                Picker("Nach dem Lesen löschen nach", selection: Binding(get: { r.nachAnsehen }, set: { w in
                    Task { await modell.selbstloeschenSetzen(Regel(nachAnsehen: w, ungesehen: r.ungesehen)) }
                })) {
                    ForEach(Texte.wahl(regelWahlNachAnsehen(), aktuell: r.nachAnsehen), id: \.self) { Text(dauerText(ms: $0)).tag($0) }
                }
                Picker("Ungelesen löschen nach", selection: Binding(get: { r.ungesehen }, set: { w in
                    Task { await modell.selbstloeschenSetzen(Regel(nachAnsehen: r.nachAnsehen, ungesehen: w)) }
                })) {
                    ForEach(Texte.wahl(regelWahlUngesehen(), aktuell: r.ungesehen), id: \.self) { Text(dauerText(ms: $0)).tag($0) }
                }
            }
        }
    }

    @ViewBuilder private var passphrase: some View {
        let staerke = neu.isEmpty ? nil : passphraseStaerke(passphrase: neu)
        karte("Passphrase ändern", "Die Passphrase schützt nur dieses Gerät.") {
            Feld(titel: "Bisherige Passphrase") { SecureField("", text: $alt).passphraseEingabe().textContentType(.password) }
            Feld(titel: "Neue Passphrase", info: staerke?.text ?? "Mindestens 12 Zeichen.") {
                SecureField("", text: $neu).passphraseEingabe().textContentType(.newPassword)
            }
            Feld(titel: "Neue Passphrase wiederholen",
                 info: !neu2.isEmpty && neu2 != neu ? "Die Passphrasen stimmen nicht überein." : nil, infoFarbe: .gefahr) {
                SecureField("", text: $neu2).passphraseEingabe().textContentType(.newPassword)
            }
            Button(modell.laeuft ? "Wird geändert …" : "Passphrase ändern") {
                Task {
                    if await modell.passphraseAendern(alt: alt, neu: neu) { alt = ""; neu = ""; neu2 = "" }
                }
            }
            .buttonStyle(.zweit)
            .disabled(modell.laeuft || alt.isEmpty || (staerke?.stufe ?? 0) < 2 || neu != neu2)
        }
    }

    @ViewBuilder private var kontoLoeschen: some View {
        karte("Konto löschen", "Löscht dein Konto auf dem Server und alle Daten auf diesem Gerät. Das lässt sich nicht rückgängig machen.") {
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
        .confirmationDialog("Gerät entfernen?", isPresented: Binding(get: { entfernen != nil }, set: { if !$0 { entfernen = nil } }),
                            titleVisibility: .visible, presenting: entfernen) { g in
            Button("Gerät entfernen", role: .destructive) { Task { await modell.entfernen(g); offen = nil } }
            Button("Abbrechen", role: .cancel) {}
        } message: { g in
            Text("\(GeraeteModell.name(g)) verliert sofort den Zugang und löscht beim nächsten Verbinden alle Chat-Daten.")
        }
    }
}

/// Emergency passphrase (BA-19 T07).
struct NotfallAnsicht: View {
    @State var modell: SicherheitsEinstellungen
    @State private var passphrase = ""
    @State private var notfall = ""

    var body: some View {
        Blatt {
            Text("Notfall-Passphrase").titel()
            Text("Wirst du gezwungen, den Chat zu entsperren, gib statt deiner Passphrase die Notfall-Passphrase ein. Die App öffnet sich dann scheinbar normal, zeigt aber keine Chats und keine Kontakte – und löscht im Hintergrund alles auf diesem Gerät und meldet es vom Konto ab.")
            Text("Ehrlich gesagt: Wer genau hinsieht, merkt, dass etwas fehlt. Die Notfall-Passphrase schützt deine Chats, nicht unbedingt dich.")
                .font(.info).foregroundStyle(Color.leise)
            if modell.notfall {
                Marke(text: "Eingerichtet", ton: .gut)
                Button("Notfall-Passphrase entfernen") { Task { await modell.notfallEntfernen() } }
                    .buttonStyle(.zweit).disabled(modell.laeuft)
            }
            Feld(titel: "Deine Passphrase", info: "Zur Bestätigung.") {
                SecureField("", text: $passphrase).passphraseEingabe().textContentType(.password)
            }
            let staerke = notfall.isEmpty ? nil : passphraseStaerke(passphrase: notfall)
            Feld(titel: modell.notfall ? "Neue Notfall-Passphrase" : "Notfall-Passphrase",
                 info: staerke?.text ?? "Muss sich von deiner Passphrase unterscheiden. Mindestens 12 Zeichen.") {
                SecureField("", text: $notfall).passphraseEingabe().textContentType(.newPassword)
            }
            Button(modell.laeuft ? "Wird gespeichert …" : "Notfall-Passphrase speichern") {
                Task {
                    if await modell.notfallSetzen(passphrase: passphrase, notfall: notfall) { passphrase = ""; notfall = "" }
                }
            }
            .buttonStyle(.haupt)
            .disabled(modell.laeuft || passphrase.isEmpty || (staerke?.stufe ?? 0) < 2 || notfall == passphrase)
            if let m = modell.meldung { Text(m).foregroundStyle(Color.gut) }
            Fehlerzeile(text: modell.fehler)
        }
        .navigationBarTitleDisplayMode(.inline)
        .task { await modell.laden() }
    }
}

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
                    "Standardmäßig läuft die Verbindung über Tor; der Server sieht dann nicht, von welcher IP-Adresse du kommst.",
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

/// Tor failure dialog (BA-20, D-26: never a silent fallback).
struct TorDialog: ViewModifier {
    @Environment(AppModell.self) private var app
    @State private var gezeigt: TorPhase?

    func body(content: Content) -> some View {
        let t = torTexte()
        let fehler = app.tor.map { $0.phase == .fehler || $0.phase == .blockiert } ?? false
        content.alert(t.fehlerTitel, isPresented: Binding(get: { fehler && gezeigt != app.tor?.phase },
                                                          set: { if !$0 { gezeigt = app.tor?.phase } })) {
            Button(t.weiterVersuchen) {
                gezeigt = app.tor?.phase
                Task { try? await app.klient?.torStarten() }
            }
            Button(t.ohneTor, role: .destructive) {
                gezeigt = app.tor?.phase
                Task { await app.klient?.ohneTorVerbinden() }
            }
        } message: {
            Text(t.fehlerText)
        }
    }
}
