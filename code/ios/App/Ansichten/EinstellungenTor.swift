import ChatLogik
import Klient
import SwiftUI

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

/// Tor card in the settings (status and explanation).
struct TorKarte: View {
    @Environment(AppModell.self) private var app
    let modell: SicherheitsEinstellungen

    var body: some View {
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
}

/// „Die App verbindet sich über Tor …“ in the usage notes and the intro (AE-17).
struct TorHinweis: View {
    var body: some View {
        Label(torTexte().hinweis, systemImage: "network.badge.shield.half.filled")
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityIdentifier("tor-hinweis")
    }
}
