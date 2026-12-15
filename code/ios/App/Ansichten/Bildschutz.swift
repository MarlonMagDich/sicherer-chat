import ChatLogik
import SwiftUI
import UIKit

/// Screen protection (BA-23/T01, AE-16/T11), always on: the whole window is rendered inside the
/// content layer of a secure text field, which iOS leaves out of screenshots, recordings and
/// mirroring (`Fensterschutz`). On top: cover while inactive (app switcher snapshot) and while the
/// screen is captured; notice after a screenshot. A photo taken with another device stays possible.
struct BildschutzModifier: ViewModifier {
    @Environment(\.scenePhase) private var szene
    @Environment(AppModell.self) private var app
    @State private var aufnahme = UIScreen.main.isCaptured
    @State private var bildschirmfoto = false

    func body(content: Content) -> some View {
        let zustand = Bildschutz.zustand(an: Start.bildschutz, aktiv: szene == .active, aufnahme: aufnahme,
                                          ohneInhalt: app.phase == .gesperrt)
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
            // Peer warning (AE-20): report whether the protection really works on this device.
            .task { await app.schutzstatusMelden(Start.bildschutz && Fensterschutz.aktiv) }
            .onChange(of: szene) { _, neu in
                if neu == .active { Task { await app.schutzstatusMelden(Start.bildschutz && Fensterschutz.aktiv) } }
            }
            .onReceive(NotificationCenter.default.publisher(for: UIScreen.capturedDidChangeNotification)) { _ in
                aufnahme = UIScreen.main.isCaptured
            }
            .onReceive(NotificationCenter.default.publisher(for: UIApplication.userDidTakeScreenshotNotification)) { _ in
                bildschirmfoto = true
                // AE-20: the affected contacts learn about it (encrypted), even if protected.
                Task { await app.bildschirmfotoGemacht() }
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

    private static weak var leinwand: CALayer?
    /// Held here, never added to the view hierarchy: as a subview of the window, UIKit re-inserts
    /// its layer under the window's layer when it reorders subviews (e.g. going to the
    /// background), which closes a layer cycle and CoreAnimation aborts the app (FE-01).
    private static var feld: UITextField?

    static func anwenden(_ w: UIWindow) {
        guard fenster !== w, let oben = w.layer.superlayer else { return }
        let f = UITextField(frame: .zero)
        // UI tests (`CHAT_BILDSCHUTZ=sichtbar`): same layer setup, not blanked, so the layout
        // review sees whether the window is drawn in place.
        f.isSecureTextEntry = !Start.bildschutzSichtbar
        f.isUserInteractionEnabled = false
        f.layoutIfNeeded()
        // iOS 17+: the secure canvas is the last sublayer (before: the first).
        guard let l = f.layer.sublayers?.last else { return }
        oben.addSublayer(f.layer)
        l.addSublayer(w.layer)
        feld = f
        fenster = w
        leinwand = l
        aktiv = true
        ausrichten()
    }

    /// The canvas does not sit at the screen origin (the field centres its text), so the window
    /// would be drawn shifted (AU-10). Cancel the offset with a sublayer transform; view frames
    /// and hit testing stay untouched. Called again on every layout pass of the probe.
    static func ausrichten() {
        guard let l = leinwand, let w = fenster, let oben = l.superlayer?.superlayer else { return }
        l.sublayerTransform = CATransform3DIdentity
        let p = oben.convert(CGPoint.zero, from: l)
        let soll = w.frame.origin
        l.sublayerTransform = CATransform3DMakeTranslation(soll.x - p.x, soll.y - p.y, 0)
    }
}

/// Invisible probe that hands its window to `Fensterschutz` once it is attached.
private struct FensterSonde: UIViewRepresentable {
    final class Sonde: UIView {
        override func didMoveToWindow() {
            super.didMoveToWindow()
            if let w = window { Fensterschutz.anwenden(w) }
        }
        override func layoutSubviews() {
            super.layoutSubviews()
            Fensterschutz.ausrichten()
        }
    }
    func makeUIView(context: Context) -> Sonde { Sonde() }
    func updateUIView(_ uiView: Sonde, context: Context) {}
}

extension View {
    func bildschutz() -> some View { modifier(BildschutzModifier()) }
}
