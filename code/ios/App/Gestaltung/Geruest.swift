import ChatLogik
import Klient
import SwiftUI

/// Pulsing opacity (AE-23); static with „Bewegung reduzieren“ (and in UI tests, which wait for
/// running animations). Computed per frame: a `repeatForever` animation already running does not
/// stop when „Bewegung reduzieren“ is switched on.
private struct Puls: ViewModifier {
    let an: Bool
    @Environment(\.accessibilityReduceMotion) private var reduziert
    /// Monotonic: a changed device clock does not hold the pulse.
    @State private var beginn = ContinuousClock.now

    private var ruhig: Bool { reduziert || (Start.uiTest && !Start.testPuls) }
    private var laeuft: Bool { an && !ruhig }

    func body(content: Content) -> some View {
        TimelineView(.animation(minimumInterval: 1.0 / 30, paused: !laeuft)) { _ in
            content
                .opacity(laeuft ? Pulsieren.deckkraft(nach: beginn.duration(to: .now) / .seconds(1))
                                : Pulsieren.ziel(an: an, ruhig: ruhig))
                .animation(ruhig ? nil : .easeOut(duration: 0.2), value: an)
        }
        .onChange(of: laeuft) { _, neu in if neu { beginn = .now } }
    }
}

extension View {
    func pulsieren(_ an: Bool = true) -> some View { modifier(Puls(an: an)) }
}

#if DEBUG
/// UI test of „Bewegung reduzieren“ (`CHAT_PULS=1`): a skeleton and a bubble being sent stay visible;
/// the marker names the setting the app sees.
struct Pulsprobe: View {
    @Environment(\.accessibilityReduceMotion) private var reduziert
    @State private var modell = ChatModell(klient: Klient(noHandle: .init()), gruppe: "probe")
    private let nachricht = NachrichtAnsicht(
        id: "probe", eigen: true, text: "Wird gerade gesendet", zeitMs: 1, zustand: nil, sendestatus: .sendet,
        absender: nil, absenderMarke: "", absenderWarnung: nil, datei: nil, einmal: false, geoeffnet: false,
        geoeffnetVon: [], unbekannt: false, loeschtInMs: 0, system: false)

    var body: some View {
        VStack(spacing: Tokens.Abstand.m) {
            Text(verbatim: "·").accessibilityIdentifier(reduziert ? "bewegung-reduziert" : "bewegung-normal")
            Geruest(art: .zeilen)
            Blase(n: nachricht, gruppe: false, modell: modell).accessibilityIdentifier("sendende-blase")
            Spacer()
        }
        .padding()
        .background(Color.hintergrund)
    }
}
#endif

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
