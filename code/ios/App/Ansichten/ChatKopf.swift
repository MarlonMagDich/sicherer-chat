import ChatLogik
import Klient
import SwiftUI

/// Title in the navigation bar with the typing indicator below (AE-23).
struct ChatTitel: View {
    let titel: String
    /// „tippt…“ or nil.
    let tippt: String?

    var body: some View {
        VStack(spacing: 0) {
            Text(titel).font(.headline).lineLimit(1)
            if let tippt {
                Text(tippt).font(.caption).foregroundStyle(Color.leise).lineLimit(1)
                    .accessibilityIdentifier("tippt")
            }
        }
        .accessibilityElement(children: .contain)
    }
}

/// Chat header part: warnings above the messages and the self-destruct rule sheet.
struct ChatWarnungen: View {
    let modell: ChatModell

    var body: some View {
        if modell.schluesselGeaendert {
            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                Text("Schlüssel geändert").font(.kartentitel)
                Text("Die Schlüssel von \(modell.titel) haben sich geändert. Der Chat ist pausiert, bis du die Änderung bestätigst. Vergleiche danach am besten die Sicherheitsnummer erneut.")
                Button("Bestätigen") { Task { await modell.schluesselBestaetigen() } }.buttonStyle(.haupt)
            }
            .warnkasten()
        }
        if let k = modell.kontakt, k.neuesGeraet {
            NeuesGeraetHinweis(name: k.name, gruppe: k.gruppe)
        }
        if modell.gestoert {
            VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
                Text(modell.istGruppe ? "Gruppe gestört" : "Chat gestört").font(.kartentitel)
                Text(modell.istGruppe
                     ? "Diese Gruppe ist gestört: Ein Mitglied hat einen ungültigen Schlüsselwechsel gesendet. Lege eine neue Gruppe ohne dieses Mitglied an."
                     : "Dieser Chat ist gestört: Ein Gerät in diesem Chat hat einen ungültigen Schlüsselwechsel gesendet. Lösche den Kontakt und füge ihn neu hinzu, wenn du ihm weiter vertraust.")
            }
            .warnkasten()
        }
    }
}

/// Compact banner at the chat top listing every warning (AE-20); „i“ shows the details.
struct WarnBanner: View {
    let warnungen: [Chatwarnung]
    @State private var detail: Chatwarnung?

    var body: some View {
        if !warnungen.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(warnungen) { w in
                    HStack(spacing: Tokens.Abstand.s) {
                        Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(Color.gefahr)
                            .accessibilityHidden(true)
                        Text(w.titel).font(.footnote.weight(.semibold)).foregroundStyle(Color.text)
                            .frame(maxWidth: .infinity, alignment: .leading)
                        Button { detail = w } label: {
                            Image(systemName: "info.circle")
                                .frame(width: Tokens.tippflaeche, height: Tokens.tippflaeche)
                        }
                        .accessibilityLabel("Details: \(w.titel)")
                        .accessibilityIdentifier("warnung-info-\(w.id)")
                    }
                    // Own container: otherwise the row identifier overrides the one of the info button.
                    .accessibilityElement(children: .contain)
                    .accessibilityIdentifier("warnung-\(w.id)")
                }
            }
            .padding(.leading, Tokens.Abstand.m)
            .background(Color.gefahr.opacity(0.12))
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("warnbanner")
            .alert(detail?.titel ?? "", isPresented: Binding(get: { detail != nil }, set: { if !$0 { detail = nil } })) {
                Button("OK", role: .cancel) {}
            } message: {
                Text(detail?.text ?? "")
            }
        }
    }
}

/// Self-destruct rule of this chat.
struct RegelBogen: View {
    let modell: ChatModell
    @Environment(\.dismiss) private var schliessen
    @State private var nachAnsehen: UInt64 = 0
    @State private var ungesehen: UInt64 = 0
    @State private var fehler: String?
    @State private var anfang: Regel?
    @State private var speichert = false
    @State private var gespeichert = false
    @State private var nachfrage = false

    /// Picker differs from the rule shown when the sheet opened (AE-20: unsaved-changes notice).
    private var geaendert: Bool {
        guard let a = anfang, !gespeichert else { return false }
        return a.nachAnsehen != nachAnsehen || a.ungesehen != ungesehen
    }

    /// Saves with spinner, shows „Gespeichert“ briefly, then closes (AE-20).
    private func speichern(_ r: Regel?) async {
        speichert = true
        fehler = nil
        let ok = await modell.regelSetzen(r)
        speichert = false
        guard ok else { fehler = "Das hat nicht geklappt."; return }
        gespeichert = true
        // Slow CI simulators query the screen less than once per second.
        try? await Task.sleep(for: .milliseconds(Start.uiTest ? 5000 : 900))
        schliessen()
    }

    private func abbrechen() {
        if geaendert { nachfrage = true } else { schliessen() }
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Text(modell.istGruppe
                         ? "Gilt für alle Mitglieder und wird verschlüsselt an die Gruppe übertragen."
                         : "Gilt für euch beide und wird verschlüsselt an \(modell.titel.isEmpty ? "deinen Kontakt" : modell.titel) übertragen.")
                        .font(.info).foregroundStyle(Color.leise)
                    Picker("Nach dem Lesen löschen nach", selection: $nachAnsehen) {
                        ForEach(Texte.wahl(regelWahlNachAnsehen(), aktuell: nachAnsehen), id: \.self) { Text(dauerText(ms: $0)).tag($0) }
                    }
                    Picker("Ungelesen löschen nach", selection: $ungesehen) {
                        ForEach(Texte.wahl(regelWahlUngesehen(), aktuell: ungesehen), id: \.self) { Text(dauerText(ms: $0)).tag($0) }
                    }
                }
                .disabled(speichert || gespeichert)
                Section {
                    Button {
                        Task { await speichern(Regel(nachAnsehen: nachAnsehen, ungesehen: ungesehen)) }
                    } label: {
                        HStack(spacing: Tokens.Abstand.s) {
                            if speichert { ProgressView() }
                            Text(speichert ? "Wird gespeichert …" : "Speichern")
                        }
                    }
                    .disabled(speichert || gespeichert)
                    .accessibilityIdentifier("regel-speichern")
                    if gespeichert {
                        Label("Gespeichert", systemImage: "checkmark.circle.fill")
                            .foregroundStyle(Color.akzent)
                    }
                    if modell.regel != nil {
                        Button("Standard verwenden") { Task { await speichern(nil) } }
                            .disabled(speichert || gespeichert)
                    }
                    Fehlerzeile(text: fehler)
                }
            }
            .navigationTitle("Selbstlöschung für diesen Chat")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Abbrechen") { abbrechen() } }
                // The row in the form can lie below the visible part of the sheet (iPhone SE).
                ToolbarItem(placement: .confirmationAction) {
                    if gespeichert {
                        Image(systemName: "checkmark.circle.fill").foregroundStyle(Color.akzent)
                            .accessibilityLabel("Gespeichert")
                            .accessibilityIdentifier("regel-gespeichert")
                    }
                }
            }
            .onAppear {
                // An open keyboard would cover most of the half-height sheet.
                UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
                let r = modell.regel ?? modell.standardRegel ?? Regel(nachAnsehen: 86_400_000, ungesehen: 345_600_000)
                nachAnsehen = r.nachAnsehen
                ungesehen = r.ungesehen
                anfang = r
            }
            .confirmationDialog("Ungespeicherte Änderungen – speichern oder verwerfen?", isPresented: $nachfrage, titleVisibility: .visible) {
                Button("Speichern") { Task { await speichern(Regel(nachAnsehen: nachAnsehen, ungesehen: ungesehen)) } }
                Button("Verwerfen", role: .destructive) { schliessen() }
                Button("Weiter bearbeiten", role: .cancel) {}
            }
        }
        .presentationDetents([.medium, .large])
        // Swipe down / tap into the chat with unsaved changes: ask instead of closing.
        .interactiveDismissDisabled(geaendert || speichert)
        .background(SchliessVersuch(aktiv: geaendert && !speichert) { nachfrage = true })
    }
}

/// Reports a blocked swipe-/tap-to-dismiss of the surrounding sheet (UIKit delegate; SwiftUI has
/// no callback). Forwards everything else to SwiftUI's own delegate so the binding stays correct.
struct SchliessVersuch: UIViewControllerRepresentable {
    let aktiv: Bool
    let versuch: () -> Void

    func makeUIViewController(context: Context) -> Halter { Halter() }

    func updateUIViewController(_ halter: Halter, context: Context) {
        halter.aktiv = aktiv
        halter.versuch = versuch
    }

    final class Halter: UIViewController, UIAdaptivePresentationControllerDelegate {
        var aktiv = false
        var versuch: () -> Void = {}
        private weak var vorher: UIAdaptivePresentationControllerDelegate?

        override func viewDidAppear(_ animated: Bool) {
            super.viewDidAppear(animated)
            var oben: UIViewController = self
            while let p = oben.parent { oben = p }
            guard let pc = oben.presentationController, pc.delegate !== self else { return }
            vorher = pc.delegate
            pc.delegate = self
        }

        func presentationControllerShouldDismiss(_ pc: UIPresentationController) -> Bool {
            !aktiv && (vorher?.presentationControllerShouldDismiss?(pc) ?? true)
        }

        func presentationControllerDidAttemptToDismiss(_ pc: UIPresentationController) {
            if aktiv { versuch() }
            vorher?.presentationControllerDidAttemptToDismiss?(pc)
        }

        func presentationControllerWillDismiss(_ pc: UIPresentationController) {
            vorher?.presentationControllerWillDismiss?(pc)
        }

        func presentationControllerDidDismiss(_ pc: UIPresentationController) {
            vorher?.presentationControllerDidDismiss?(pc)
        }
    }
}
