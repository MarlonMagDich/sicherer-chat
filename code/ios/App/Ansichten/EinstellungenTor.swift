import ChatLogik
import Klient
import SwiftUI

/// Tor card in the settings: always on (D-34), explanation, push note and live status.
struct TorKarte: View {
    @Environment(AppModell.self) private var app

    var body: some View {
        let t = torTexte()
        VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
            Label(t.titel, systemImage: "network.badge.shield.half.filled")
                .font(.kartentitel).accessibilityIdentifier("tor")
            Text(t.erklaerung).font(.info).foregroundStyle(Color.leise)
            Text(t.pushHinweis).font(.info).foregroundStyle(Color.leise)
            if let s = app.tor {
                if s.phase == .startet || s.phase == .blockiert {
                    TorFortschritt(status: s)
                } else {
                    Text(s.text).font(.footnote).foregroundStyle(Color.leise)
                        .accessibilityIdentifier("tor-status")
                }
            }
        }
        .karte()
    }
}

/// Tor bootstrap progress: bar plus phase text (D-34: every loading spot shows progress).
struct TorFortschritt: View {
    let status: TorStatus

    var body: some View {
        VStack(alignment: .leading, spacing: Tokens.Abstand.xs) {
            ProgressView(value: Double(status.prozent), total: 100).tint(Color.akzent)
            Text(status.text).font(.info).foregroundStyle(Color.leise)
                .fixedSize(horizontal: false, vertical: true)
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel(status.text)
        .accessibilityIdentifier("tor-fortschritt")
    }
}

/// Start screen while the core opens: Tor is starting with progress and phase text.
struct TorStartAnsicht: View {
    @Environment(AppModell.self) private var app

    var body: some View {
        let t = torTexte()
        VStack(spacing: Tokens.Abstand.m) {
            Image(systemName: "network.badge.shield.half.filled")
                .font(.system(size: 44)).foregroundStyle(Color.akzent).accessibilityHidden(true)
            Text(t.startTitel).font(.title3.weight(.semibold)).multilineTextAlignment(.center)
            if let s = app.tor, s.phase != .aus {
                TorFortschritt(status: s)
            } else {
                ProgressView()
            }
            Text(t.hinweis).font(.info).foregroundStyle(Color.leise).multilineTextAlignment(.center)
        }
        .padding(Tokens.Abstand.l)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .seite()
    }
}

/// Thin bar above every screen while Tor bootstraps, so waiting is never silent (D-34).
struct TorLeiste: View {
    let status: TorStatus

    var body: some View {
        TorFortschritt(status: status)
            .padding(.horizontal, Tokens.Abstand.m)
            .padding(.vertical, Tokens.Abstand.s)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.bar)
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
