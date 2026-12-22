import ChatLogik
import Klient
import SwiftUI

/// Lock screen (port of Entsperren.svelte): Face ID first when set up, passkey, passphrase.
struct EntsperrenAnsicht: View {
    @Environment(AppModell.self) private var app
    @Environment(\.scenePhase) private var szene
    @State private var modell: Entsperren
    @State private var vergessen = false
    @FocusState private var feld: Bool

    init(klient: Klient) { _modell = State(initialValue: Entsperren(klient: klient)) }

    var body: some View {
        Blatt {
            if app.wartetAufTor {
                torWarten
            } else if modell.geoeffnet {
                HStack(spacing: Tokens.Abstand.s) {
                    ProgressView()
                    Text("Chats werden geöffnet …").foregroundStyle(Color.leise)
                }
                .frame(maxWidth: .infinity, minHeight: 200)
                .accessibilityIdentifier("wird-geoeffnet")
            } else {
                sperre
            }
        }
        // Without Face ID the passphrase field gets the focus.
        .task { if !modell.mitGeraet { feld = true } }
        // AE-23 (replaces AE-17): Face ID right away when set up, once per lock.
        .onChange(of: szene, initial: true) { _, s in
            if s == .background { modell.verlassen() }
            if s == .active && modell.startabfrage(selbstGesperrt: app.selbstGesperrt) { versuchen(.geraet) }
        }
        .confirmationDialog("Ohne Passphrase lässt sich nichts wiederherstellen.", isPresented: $vergessen,
                            titleVisibility: .visible) {
            Button("Daten auf diesem Gerät löschen", role: .destructive) { app.lokalLoeschen() }
            Button("Abbrechen", role: .cancel) {}
        } message: {
            Text("Du kannst die Daten auf diesem Gerät löschen und ein neues Konto erstellen oder dieses Gerät neu mit deinem Konto verbinden. Deine Chats und Kontakte auf diesem Gerät sind dann weg.")
        }
    }

    /// Unlocked, Tor still starting (AE-23); the app opens by itself once it is connected.
    private var torWarten: some View {
        VStack(alignment: .leading, spacing: Tokens.Abstand.m) {
            Label("Entsperrt – Tor wird aufgebaut…", systemImage: "lock.open").font(.headline)
                .accessibilityIdentifier("entsperrt-warte-auf-tor")
            if app.tor?.phase == .fehler {
                Text(app.tor?.text ?? "").font(.info).foregroundStyle(Color.gefahr)
                Button(torTexte().erneutVersuchen) { Task { await app.torErneutVersuchen() } }
                    .buttonStyle(.zweit).disabled(app.torVersuchLaeuft)
            } else if let s = app.tor {
                TorFortschritt(status: s)
            }
        }
        .frame(maxWidth: .infinity, minHeight: 200)
    }

    /// Lock screen controls; unlocking is local and does not wait for Tor (AE-23).
    @ViewBuilder private var sperre: some View {
            Text("Gesperrt").titel()
            Text("Deine Chats sind auf diesem Gerät verschlüsselt. Entsperre sie, um sie zu öffnen.")
                .foregroundStyle(Color.leise)
            if modell.mitGeraet {
                Button("Mit \(Geraeteschluessel.biometrieName) entsperren") { versuchen(.geraet) }
                    .buttonStyle(.haupt).disabled(modell.laeuft)
            }
            if modell.mitPasskey && Passkeydienst.verfuegbar {
                Button("Mit Passkey entsperren") { versuchen(.passkey) }
                    .buttonStyle(modell.mitGeraet ? .zweit : .haupt).disabled(modell.laeuft)
            }
            Feld(titel: "Passphrase") {
                SecureField("", text: $modell.passphrase).passphraseEingabe()
                    .textContentType(.password).focused($feld)
                    .submitLabel(.go).onSubmit { versuchen(.passphrase) }
                    .accessibilityIdentifier("passphrase-eingabe")
            }
            TimelineView(.periodic(from: .now, by: 1)) { kontext in
                VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                    if let w = modell.warteText(kontext.date) {
                        Text(w).font(.info).foregroundStyle(Color.leise)
                    }
                    Button(modell.laeuft ? "Wird entsperrt …" : "Entsperren") { versuchen(.passphrase) }
                        .buttonStyle(.haupt)
                        .disabled(modell.laeuft || modell.passphrase.isEmpty || modell.wartet(kontext.date))
                        .accessibilityIdentifier("entsperren")
                }
            }
            Fehlerzeile(text: modell.fehler)
            if let v = modell.versuche, !v.hinweis.isEmpty, v.anzahl > 0 {
                Text(v.hinweis).font(.info).foregroundStyle(Color.leise)
            }
            Button("Passphrase vergessen?") { vergessen = true }
                .font(.info).foregroundStyle(Color.leise).padding(.top, Tokens.Abstand.s)
    }

    private func versuchen(_ weg: Entsperren.Weg) {
        Task { if await modell.versuchen(weg) { await app.geoeffnet() } }
    }
}

/// Settings → „Entsperren“: ways, notes on keeping passphrase/passkey, auto-lock (T05).
struct EntsperrEinstellungen: View {
    @State var modell: Entsperrwege

    var body: some View {
        Blatt {
            Text("Entsperren").titel()
            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                Text("\(Geraeteschluessel.biometrieName) (empfohlen)").font(.kartentitel)
                Text("Der Schlüssel liegt im Secure Enclave dieses iPhones. Er wird nicht synchronisiert, ist in keinem Backup und funktioniert nur mit deinem Gesicht bzw. Finger auf genau diesem Gerät. Änderst du \(Geraeteschluessel.biometrieName), brauchst du einmal die Passphrase.")
                    .font(.info).foregroundStyle(Color.leise)
                if modell.mitGeraet {
                    Marke(text: "Eingerichtet", ton: .gut)
                } else if Geraeteschluessel.verfuegbar {
                    Button("\(Geraeteschluessel.biometrieName) einrichten") { Task { await modell.geraetEinrichten(freigabe: Geraeteschluessel.freigeben) } }
                        .buttonStyle(.haupt).disabled(modell.laeuft)
                } else {
                    Text("Auf diesem Gerät ist \(Geraeteschluessel.biometrieName) nicht eingerichtet.").font(.info)
                }
            }
            .karte()
            if Passkeydienst.verfuegbar {
                VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                    Text("Passkey").font(.kartentitel)
                    Text("Entsperren mit einem Passkey, z. B. im iCloud-Schlüsselbund oder in deinem Passwortmanager.")
                        .font(.info)
                    Text("Hinweis: Passkeys werden meist mit deinen anderen Geräten und dem Konto deines Passwortmanagers synchronisiert. Wer Zugriff auf dieses Konto hat, kann den Passkey nutzen – zusätzlich braucht er aber dieses Gerät. Funktioniert nur mit Passkeys, die die PRF-Erweiterung unterstützen.")
                        .font(.info).foregroundStyle(Color.leise)
                    Button("Passkey hinzufügen") { Task { await modell.passkeyHinzufuegen() } }
                        .buttonStyle(.zweit).disabled(modell.laeuft)
                }
                .karte()
            }
            Text("Eingerichtet").abschnitt()
            ForEach(modell.wege, id: \.id) { w in
                HStack {
                    Text(Entsperrwege.name(w, biometrie: Geraeteschluessel.biometrieName))
                    Spacer()
                    if w.art == .plattform || w.art == .passkey {
                        Button("Entfernen", role: .destructive) { Task { await modell.entfernen(w) } }
                            .font(.info).disabled(modell.laeuft)
                    }
                }
                .karte()
            }
            Text("Passphrase als Reserve").abschnitt()
            Text("Die Passphrase öffnet den Chat immer – auch wenn \(Geraeteschluessel.biometrieName) oder der Passkey nicht mehr gehen. Bewahre sie gut auf.")
            AufbewahrungsHinweis()
            if let e = modell.einstellungen {
                Text("Automatisch sperren").abschnitt()
                Picker("Automatisch sperren nach", selection: Binding(
                    get: { e.sperrzeit }, set: { s in Task { await modell.sperrzeitSetzen(s) } })) {
                    ForEach(Entsperrwege.sperrzeiten, id: \.1) { Text($0.1).tag($0.0) }
                }
                .pickerStyle(.segmented)
                Text("Im Hintergrund sperrt sich die App nach dieser Zeit; zum Öffnen brauchst du \(Geraeteschluessel.biometrieName), einen Passkey oder die Passphrase.")
                    .font(.info).foregroundStyle(Color.leise)
            }
            if let m = modell.meldung { Text(m).font(.info).foregroundStyle(Color.gut) }
            Fehlerzeile(text: modell.fehler)
        }
        .navigationBarTitleDisplayMode(.inline)
        .task { await modell.laden() }
    }
}
