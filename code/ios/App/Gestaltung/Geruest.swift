import ChatLogik
import SwiftUI

/// Pulsing opacity (AE-23); static with „Bewegung reduzieren“ (and in UI tests, which wait for
/// running animations).
private struct Puls: ViewModifier {
    let an: Bool
    @Environment(\.accessibilityReduceMotion) private var reduziert
    @State private var deckkraft = Pulsieren.hell

    private var ruhig: Bool { reduziert || Start.uiTest }

    func body(content: Content) -> some View {
        content.opacity(deckkraft)
            .onAppear { setzen() }
            .onChange(of: an) { _, _ in setzen() }
            .onChange(of: reduziert) { _, _ in setzen() }
    }

    private func setzen() {
        let ziel = Pulsieren.ziel(an: an, ruhig: ruhig)
        guard ziel != deckkraft else { return }
        if an && !ruhig {
            withAnimation(.easeInOut(duration: Pulsieren.dauer).repeatForever(autoreverses: true)) { deckkraft = ziel }
        } else {
            withAnimation(ruhig ? nil : .easeOut(duration: 0.2)) { deckkraft = ziel }
        }
    }
}

extension View {
    func pulsieren(_ an: Bool = true) -> some View { modifier(Puls(an: an)) }
}

/// Skeleton tiles in place of content that is still loading (AE-23).
struct Geruest: View {
    let art: Geruestart
    var anzahl: Int?

    var body: some View {
        VStack(alignment: .leading, spacing: art == .zeilen ? 0 : Tokens.Abstand.m) {
            ForEach(Array(art.kacheln.prefix(anzahl ?? .max).enumerated()), id: \.offset) { i, zeilen in
                kachel(i, zeilen)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .pulsieren()
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Geruestart.text)
        .accessibilityIdentifier("geruest")
    }

    @ViewBuilder private func kachel(_ i: Int, _ zeilen: [Double]) -> some View {
        switch art {
        case .zeilen:
            GeruestZeilen(breiten: zeilen).padding(.vertical, 12)
        case .karten:
            GeruestZeilen(breiten: zeilen).karte()
        case .blasen:
            GeometryReader { g in
                RoundedRectangle(cornerRadius: Tokens.radiusKarte).fill(Color.rand)
                    .frame(width: g.size.width * (zeilen.first ?? 0.5))
                    .frame(maxWidth: .infinity, alignment: i.isMultiple(of: 2) ? .leading : .trailing)
            }
            .frame(height: 40)
        }
    }
}

/// Bars in place of text lines, the first one (title) a little higher.
private struct GeruestZeilen: View {
    let breiten: [Double]

    var body: some View {
        VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
            ForEach(Array(breiten.enumerated()), id: \.offset) { i, b in
                GeometryReader { g in
                    RoundedRectangle(cornerRadius: 4).fill(Color.rand).frame(width: g.size.width * b)
                }
                .frame(height: i == 0 ? 16 : 12)
            }
        }
    }
}
