import ChatLogik
import SwiftUI
import UIKit

/// Screen protection (BA-23/T01): covers the content while the app is inactive (so the app
/// switcher snapshot shows no messages) and while the screen is recorded, mirrored or shared
/// (`UIScreen.capturedDidChangeNotification`); shows a notice after a screenshot. iOS cannot
/// block screenshots – the notice says so honestly.
struct BildschutzModifier: ViewModifier {
    @Environment(Geraeteeinstellungen.self) private var geraet
    @Environment(\.scenePhase) private var szene
    @State private var aufnahme = UIScreen.main.isCaptured
    @State private var bildschirmfoto = false

    func body(content: Content) -> some View {
        let zustand = Bildschutz.zustand(an: geraet.bildschutz && !Start.uiTest, aktiv: szene == .active,
                                         aufnahme: aufnahme)
        content
            .overlay {
                if zustand != .frei { Abdeckung(aufnahme: zustand == .aufnahme) }
            }
            .overlay(alignment: .top) {
                if bildschirmfoto && geraet.bildschutz {
                    Text(Bildschutz.bildschirmfotoText)
                        .font(.info)
                        .warnkasten()
                        .background(Color.flaeche, in: RoundedRectangle(cornerRadius: Tokens.radius))
                        .padding(.horizontal, Tokens.Abstand.m)
                        .transition(.move(edge: .top).combined(with: .opacity))
                        .onTapGesture { bildschirmfoto = false }
                        .accessibilityIdentifier("bildschirmfoto-hinweis")
                }
            }
            .animation(.default, value: bildschirmfoto)
            .onReceive(NotificationCenter.default.publisher(for: UIScreen.capturedDidChangeNotification)) { _ in
                aufnahme = UIScreen.main.isCaptured
            }
            .onReceive(NotificationCenter.default.publisher(for: UIApplication.userDidTakeScreenshotNotification)) { _ in
                bildschirmfoto = true
                Task {
                    try? await Task.sleep(for: .seconds(6))
                    bildschirmfoto = false
                }
            }
    }
}

/// Opaque cover with the app name; with a notice while the screen is recorded.
private struct Abdeckung: View {
    let aufnahme: Bool

    var body: some View {
        VStack(spacing: Tokens.Abstand.m) {
            Image(systemName: aufnahme ? "record.circle" : "lock.fill")
                .font(.system(size: 44)).foregroundStyle(Color.akzent)
            Text("Sicherer Chat").titel()
            if aufnahme {
                Text(Bildschutz.aufnahmeText)
                    .multilineTextAlignment(.center).foregroundStyle(Color.leise)
                    .accessibilityIdentifier("aufnahme-hinweis")
            }
        }
        .padding(Tokens.Abstand.l)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.hintergrund.ignoresSafeArea())
    }
}

extension View {
    func bildschutz() -> some View { modifier(BildschutzModifier()) }
}
