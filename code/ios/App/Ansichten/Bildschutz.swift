import ChatLogik
import SwiftUI
import UIKit

/// Screen protection (BA-23/T01, AE-16/T11), always on: the whole window is rendered inside the
/// content layer of a secure text field, which iOS leaves out of screenshots, recordings and
/// mirroring (`Fensterschutz`). On top: cover while inactive (app switcher snapshot) and while the
/// screen is captured; notice after a screenshot. A photo taken with another device stays possible.
struct BildschutzModifier: ViewModifier {
    @Environment(\.scenePhase) private var szene
    @State private var aufnahme = UIScreen.main.isCaptured
    @State private var bildschirmfoto = false

    func body(content: Content) -> some View {
        let zustand = Bildschutz.zustand(an: Start.bildschutz, aktiv: szene == .active, aufnahme: aufnahme)
        content
            .background { if Start.bildschutz { FensterSonde().allowsHitTesting(false) } }
            .overlay {
                if zustand != .frei { Abdeckung(aufnahme: zustand == .aufnahme) }
            }
            .overlay(alignment: .top) {
                if bildschirmfoto && Start.bildschutz {
                    Text(Bildschutz.bildschirmfotoText(geschuetzt: Fensterschutz.aktiv))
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

/// Puts the window's layer under the content layer of a secure `UITextField` (the layer iOS
/// blanks in screenshots and captures). Covers sheets, alerts and full-screen covers too, because
/// they live in the same window. `aktiv` is false if this iOS version has no such layer.
@MainActor
enum Fensterschutz {
    private(set) static var aktiv = false
    private static weak var fenster: UIWindow?

    static func anwenden(_ w: UIWindow) {
        guard fenster !== w, let oben = w.layer.superlayer else { return }
        let feld = UITextField()
        feld.isSecureTextEntry = true
        feld.isUserInteractionEnabled = false
        feld.translatesAutoresizingMaskIntoConstraints = false
        w.addSubview(feld)
        NSLayoutConstraint.activate([feld.centerXAnchor.constraint(equalTo: w.centerXAnchor),
                                     feld.centerYAnchor.constraint(equalTo: w.centerYAnchor)])
        oben.addSublayer(feld.layer)
        // iOS 17+: the secure canvas is the last sublayer (before: the first).
        guard let leinwand = feld.layer.sublayers?.last else { return }
        leinwand.addSublayer(w.layer)
        fenster = w
        aktiv = true
    }
}

/// Invisible probe that hands its window to `Fensterschutz` once it is attached.
private struct FensterSonde: UIViewRepresentable {
    final class Sonde: UIView {
        override func didMoveToWindow() {
            super.didMoveToWindow()
            if let w = window { Fensterschutz.anwenden(w) }
        }
    }
    func makeUIView(context: Context) -> Sonde { Sonde() }
    func updateUIView(_ uiView: Sonde, context: Context) {}
}

extension View {
    func bildschutz() -> some View { modifier(BildschutzModifier()) }
}
