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
    @State private var hoehen: [CGFloat] = [0, 0, 0]
    private let nachricht = NachrichtAnsicht(
        id: "probe", eigen: true, text: "Wird gerade gesendet", zeitMs: 1, zustand: nil, sendestatus: .sendet,
        absender: nil, absenderIdentitaet: nil, absenderMarke: "", absenderWarnung: nil, datei: nil, einmal: false, geoeffnet: false,
        geoeffnetVon: [], unbekannt: false, loeschtInMs: 0, system: false, systemart: nil)

    var body: some View {
        VStack(spacing: Tokens.Abstand.m) {
            Text(verbatim: "·").accessibilityIdentifier(reduziert ? "bewegung-reduziert" : "bewegung-normal")
            Geruest(art: .zeilen)
            Blase(n: nachricht, gruppe: false, modell: modell).accessibilityIdentifier("sendende-blase")
            // Chat list row: skeleton, preview loading, loaded; the UI test compares their heights (BA-37).
            // Layout heights: accessibility frames only span the visible parts, a bar is lower than its line.
            gemessen(0, GeruestChatzeile(breiten: [0.4, 0.7]))
            gemessen(1, ChatZeileAnsicht(c: zeile(ungelesen: 0), laedt: true))
            gemessen(2, ChatZeileAnsicht(c: zeile(ungelesen: 1)))
            Text(verbatim: hoehen.map { String(format: "%.2f", Double($0)) }.joined(separator: " "))
                .accessibilityIdentifier("zeilenhoehen")
            Spacer()
        }
        .padding()
        .background(Color.hintergrund)
    }

    private func gemessen(_ i: Int, _ ansicht: some View) -> some View {
        ansicht.onGeometryChange(for: CGFloat.self) { $0.size.height } action: { hoehen[i] = $0 }
    }

    private func zeile(ungelesen: UInt32) -> Chatzeile {
        var n = nachricht
        n.text = "Bis morgen 👋🏽, und das ist länger als eine einzige Zeile auf jedem Telefon"
        return Chatzeile(gruppe: "probe", titel: "anna", art: .kontakt, letzte: n, ungelesen: ungelesen, aktivitaetMs: 1,
                         pausiert: false, beendet: false, gestoert: false, ohneBildschirmschutz: [])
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

/// Bar in place of one text line in `stil`: as high as that line, so nothing moves when the text comes.
struct Geruestzeile: View {
    let breite: Double
    let stil: Font

    var body: some View {
        Text(verbatim: " ").font(stil).lineLimit(1).hidden()
            .frame(maxWidth: .infinity, alignment: .leading)
            .overlay {
                GeometryReader { g in
                    RoundedRectangle(cornerRadius: 4).fill(Color.rand)
                        .frame(width: g.size.width * breite, height: 12)
                        .frame(maxHeight: .infinity, alignment: .center)
                }
            }
    }
}

/// Skeleton of the chat list: separate list rows with the geometry of the real ones
/// (`ChatZeileAnsicht`, BA-37). VoiceOver reads the first one only.
struct GeruestChats: View {
    var body: some View {
        ForEach(Array(Geruestart.zeilen.kacheln.enumerated()), id: \.offset) { i, breiten in
            GeruestChatzeile(breiten: breiten)
                .listRowBackground(Color.hintergrund)
                .accessibilityIdentifier("geruest")
                .accessibilityHidden(i > 0)
        }
    }
}

struct GeruestChatzeile: View {
    let breiten: [Double]

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Geruestzeile(breite: breiten[0], stil: .body.weight(.semibold))
            Geruestzeile(breite: breiten[1], stil: .info)
        }
        .padding(.vertical, 4)
        .pulsieren()
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Geruestart.text)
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
