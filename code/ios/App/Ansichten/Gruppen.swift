import ChatLogik
import Klient
import SwiftUI

/// Group info (port of Gruppe.svelte): members with device type, admin actions, report, leave.
struct GruppeInfoAnsicht: View {
    @Environment(\.dismiss) private var zurueck
    @State var modell: GruppeModell
    @State private var umbenennen = false
    @State private var neuerName = ""
    @State private var verlassenFragen = false
    @State private var offenesMitglied: String?

    var body: some View {
        Blatt {
            Text(modell.gruppe?.name ?? "Gruppe").titel()
            if let g = modell.gruppe {
                if g.verlassen {
                    VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                        Text("Du bist nicht mehr in dieser Gruppe").font(.kartentitel)
                        Text("Du bekommst keine neuen Nachrichten mehr. Du kannst die Gruppe von diesem Gerät löschen.")
                        Button("Gruppe löschen") {
                            Task { if await modell.aktion({ try await $0.gruppeEntfernen(gruppe: $1) }) { zurueck() } }
                        }
                        .buttonStyle(.gefahr)
                    }
                    .karte()
                }
                if g.admin && !g.verlassen {
                    VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                        if umbenennen {
                            Feld(titel: "Neuer Gruppenname") {
                                TextField("", text: $neuerName)
                                    .onChange(of: neuerName) { _, n in if n.count > 60 { neuerName = String(n.prefix(60)) } }
                            }
                            HStack {
                                Button("Speichern") {
                                    Task {
                                        let n = neuerName.trimmingCharacters(in: .whitespaces)
                                        if await modell.aktion({ try await $0.gruppeUmbenennen(gruppe: $1, name: n) }) { umbenennen = false }
                                    }
                                }
                                .buttonStyle(.haupt).disabled(neuerName.trimmingCharacters(in: .whitespaces).isEmpty)
                                Button("Abbrechen") { umbenennen = false }.buttonStyle(.zweit)
                            }
                        } else {
                            Button("Umbenennen") { neuerName = g.name; umbenennen = true }.buttonStyle(.zweit)
                            NavigationLink("Mitglieder hinzufügen", value: Ziel.mitgliederHinzufuegen(g.gruppe))
                                .buttonStyle(.zweit).disabled(g.mitglieder.count >= Texte.maxMitglieder)
                        }
                    }
                    .karte()
                }
                if !g.verlassen {
                    StummKarte(modell: Stummschaltung(klient: modell.klient, gruppe: g.gruppe), text: Benachrichtigungstexte.stummGruppeText)
                    QuittungKarte(modell: Chatquittungen(klient: modell.klient, gruppe: g.gruppe), text: Quittungstexte.gruppe)
                }
                Text(modell.mitgliederTitel).abschnitt()
                ForEach(g.mitglieder, id: \.identitaet) { m in
                    mitglied(m, g)
                    Divider().overlay(Color.rand)
                }
                VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                    Text("Melden").font(.kartentitel)
                    Text("Schicke ausgewählte Nachrichten dieser Gruppe verschlüsselt an den Betreiber, etwa bei Spam oder Belästigung.")
                        .font(.info)
                    NavigationLink("Gruppe melden", value: Ziel.melden(g.gruppe)).buttonStyle(.zweit)
                }
                .karte()
                if !g.verlassen {
                    Button("Gruppe verlassen") { verlassenFragen = true }.buttonStyle(.gefahr)
                }
            } else if modell.fehler == nil {
                Geruest(art: .karten)
            }
            if modell.laeuft { Text("Bitte warten …").foregroundStyle(Color.leise) }
            Fehlerzeile(text: modell.fehler)
        }
        .navigationBarTitleDisplayMode(.inline)
        .task { await modell.laden() }
        .confirmationDialog("Willst du die Gruppe wirklich verlassen? Du bekommst danach keine Nachrichten mehr.",
                            isPresented: $verlassenFragen, titleVisibility: .visible) {
            if !modell.einzigerAdmin {
                Button("Gruppe verlassen", role: .destructive) {
                    Task { _ = await modell.aktion { try await $0.gruppeVerlassen(gruppe: $1) } }
                }
            }
            Button("Abbrechen", role: .cancel) {}
        } message: {
            if modell.einzigerAdmin {
                Text("Du bist der einzige Admin. Ernenne zuerst ein anderes Mitglied zum Admin.")
            }
        }
    }

    @ViewBuilder private func mitglied(_ m: MitgliedAnsicht, _ g: GruppeAnsicht) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                Text(m.eigen ? "\(m.name) (du)" : m.name).font(.body.weight(.semibold))
                Spacer()
                if g.admin && !g.verlassen && !m.eigen {
                    Button("Ändern") { offenesMitglied = offenesMitglied == m.identitaet ? nil : m.identitaet }
                        .font(.info)
                }
            }
            HStack(spacing: 6) {
                if m.admin { Marke(text: "Admin") }
                if !m.eigen && !m.marke.isEmpty { Marke(text: m.marke) }
                if let w = m.warnung { Marke(text: w, ton: .gefahr) }
                if !m.eigen { MitgliedStufe(name: m.name, identitaet: m.identitaet) }
            }
            if offenesMitglied == m.identitaet {
                HStack {
                    Button(m.admin ? "Admin-Rolle entziehen" : "Zum Admin machen") {
                        Task { _ = await modell.aktion { try await $0.gruppeAdminSetzen(gruppe: $1, identitaet: m.identitaet, admin: !m.admin) } }
                    }
                    .buttonStyle(.zweit)
                    Button("Aus der Gruppe entfernen") {
                        Task { _ = await modell.aktion { try await $0.gruppeMitgliedEntfernen(gruppe: $1, identitaet: m.identitaet) } }
                    }
                    .buttonStyle(.gefahr)
                }
                .disabled(modell.laeuft)
            }
        }
        .padding(.vertical, 4)
    }
}

/// Device type badge of a group member (T08), loaded lazily.
struct MitgliedStufe: View {
    @Environment(AppModell.self) private var app
    let name: String
    let identitaet: String
    @State private var stufe: Geraetestufe?

    var body: some View {
        Group { if let stufe { GeraetestufeMarke(stufe: stufe) } }
            .task { stufe = try? await app.klient?.mitgliedGeraetestufe(name: name, identitaet: identitaet) }
    }
}

/// New group (port of GruppeNeu.svelte).
struct GruppeNeuAnsicht: View {
    @State var modell: GruppeWahl
    @State private var pfadZiel: String?
    @Environment(\.dismiss) private var zurueck

    var body: some View {
        Blatt {
            Text(modell.bestehend == nil ? "Neue Gruppe" : "Mitglieder hinzufügen").titel()
            if modell.bestehend == nil {
                Feld(titel: "Gruppenname") {
                    TextField("", text: $modell.name)
                        .onChange(of: modell.name) { _, n in if n.count > 60 { modell.name = String(n.prefix(60)) } }
                }
            }
            Text("Kontakte auswählen (\(modell.gewaehlt.count) gewählt, höchstens \(modell.frei))").font(.body.weight(.semibold))
            if modell.kontakte.count > 6 {
                TextField("Kontakte durchsuchen", text: $modell.suche).textInputAutocapitalization(.never)
                    .padding(10).overlay(RoundedRectangle(cornerRadius: Tokens.radius).stroke(Color.feldRand))
            }
            if !modell.geladen {
                Geruest(art: .zeilen)
            } else if modell.sichtbar.isEmpty {
                Text(!modell.kontakte.isEmpty ? "Kein Kontakt passt zur Suche."
                     : (modell.bestehend != nil ? "Alle deine Kontakte sind schon in der Gruppe."
                        : "Noch keine Kontakte. Füge zuerst unter „Kontakte“ jemanden hinzu."))
                    .foregroundStyle(Color.leise)
            }
            ForEach(modell.sichtbar, id: \.gruppe) { k in
                Button { modell.umschalten(k) } label: {
                    HStack {
                        Image(systemName: modell.gewaehlt.contains(k.gruppe) ? "checkmark.circle.fill" : "circle")
                        Text(k.name)
                        Spacer()
                        if k.zustand == .schluesselGeaendert { Marke(text: "Schlüssel geändert", ton: .gefahr) }
                    }
                    .frame(minHeight: Tokens.tippflaeche)
                }
                .buttonStyle(.plain)
                .disabled(k.zustand == .schluesselGeaendert)
            }
            Text("Alle Mitglieder sehen die Benutzernamen der anderen. Wer nicht in deinen Kontakten ist, erscheint dort als „Gruppenmitglied“.")
                .font(.info).foregroundStyle(Color.leise)
            Fehlerzeile(text: modell.fehler)
            Button(modell.laeuft ? "Bitte warten …" : (modell.bestehend == nil ? "Gruppe erstellen" : "Hinzufügen")) {
                Task { if let g = await modell.ausfuehren() { pfadZiel = g } }
            }
            .buttonStyle(.haupt)
            .disabled(modell.laeuft || modell.gewaehlt.isEmpty
                      || (modell.bestehend == nil && modell.name.trimmingCharacters(in: .whitespaces).isEmpty))
        }
        .navigationBarTitleDisplayMode(.inline)
        .task { await modell.laden() }
        .onChange(of: pfadZiel) { _, g in if g != nil { zurueck() } }
    }
}

/// Adding members to an existing group.
struct MitgliederHinzufuegen: View {
    let klient: Klient
    let gruppe: String
    @State private var g: GruppeAnsicht?

    var body: some View {
        Group {
            if let g { GruppeNeuAnsicht(modell: GruppeWahl(klient: klient, bestehend: g)) } else {
                Blatt {
                    Text("Mitglieder hinzufügen").titel()
                    Geruest(art: .zeilen)
                }
            }
        }
        .task { g = try? await klient.gruppe(gruppe: gruppe) }
    }
}
