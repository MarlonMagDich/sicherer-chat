import ChatLogik
import SwiftUI
import UIKit

// SwiftUI form of the design tokens (ChatLogik.Tokens = web/src/stil/tokens.css): colours follow
// the system appearance (dark default, light variant), fonts use Dynamic Type text styles.

extension Color {
    static let hintergrund = token("bg")
    static let flaeche = token("fl")
    static let text = token("text")
    static let leise = token("leise")
    static let grau = token("grau")
    static let rand = token("rand")
    static let randHover = token("rand-hover")
    static let akzent = token("akzent")
    static let knopf = token("knopf")
    static let knopfText = token("knopf-text")
    static let feldRand = token("feld-rand")
    static let kopf = token("kopf-bg")
    static let gut = token("gut")
    static let gefahr = token("gefahr")

    static func token(_ name: String) -> Color {
        let paar = Tokens.farbe(name)
        return Color(UIColor { merkmale in
            let w = merkmale.userInterfaceStyle == .light ? paar.hell : paar.dunkel
            return UIColor(red: w.rot, green: w.gruen, blue: w.blau, alpha: w.deckkraft)
        })
    }
}

extension Font {
    /// h1: 1.75rem, 800.
    static let titel = Font.system(.title, weight: .heavy)
    /// h2: .78rem, 650, uppercase, tracking .12em (use `.abschnitt()`).
    static let abschnitt = Font.system(.caption, weight: .semibold)
    /// h3: 1.1rem, 700.
    static let kartentitel = Font.system(.headline, weight: .bold)
    /// `.info`: .9rem.
    static let info = Font.system(.subheadline)
    /// `.marke`: .875rem, 600.
    static let marke = Font.system(.footnote, weight: .semibold)
}

extension View {
    /// Page heading (h1).
    func titel() -> some View {
        font(.titel).tracking(Tokens.laufweiteH1 * 28).foregroundStyle(Color.text)
            .accessibilityAddTraits(.isHeader)
    }

    /// Section heading (h2): small caps-like, muted.
    func abschnitt() -> some View {
        font(.abschnitt).textCase(.uppercase).tracking(Tokens.laufweiteH2 * 12)
            .foregroundStyle(Color.leise).accessibilityAddTraits(.isHeader)
    }

    /// `.karte`: surface, border, large radius.
    func karte() -> some View {
        padding(.horizontal, Tokens.kartePolsterWaagrecht)
            .padding(.vertical, Tokens.kartePolsterSenkrecht)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color.flaeche, in: RoundedRectangle(cornerRadius: Tokens.radiusKarte))
            .overlay(RoundedRectangle(cornerRadius: Tokens.radiusKarte).stroke(Color.rand))
    }

    /// `.warnung`: danger border around a note.
    func warnkasten() -> some View {
        padding(.horizontal, 14.4).padding(.vertical, 12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .overlay(RoundedRectangle(cornerRadius: Tokens.radius).stroke(Color.gefahr))
    }

    /// Screen background and readable width.
    func seite() -> some View {
        frame(maxWidth: Tokens.breite).frame(maxWidth: .infinity)
            .background(Color.hintergrund.ignoresSafeArea())
            .foregroundStyle(Color.text)
            .tint(Color.akzent)
    }
}

enum Knopfart { case haupt, zweit, gefahr }

/// `.knopf` / `.knopf.zweit` / `.knopf.gefahr`, min. 44 pt touch target.
struct Knopfstil: ButtonStyle {
    var art: Knopfart = .haupt
    var breit = true
    @Environment(\.isEnabled) private var aktiv

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.body.weight(.semibold))
            .multilineTextAlignment(.center)
            .padding(.horizontal, Tokens.knopfPolsterWaagrecht)
            .padding(.vertical, Tokens.knopfPolsterSenkrecht)
            .frame(minHeight: Tokens.tippflaeche)
            .frame(maxWidth: breit ? .infinity : nil)
            .foregroundStyle(vordergrund)
            .background(hintergrund, in: RoundedRectangle(cornerRadius: Tokens.radius))
            .overlay {
                if art == .zweit {
                    RoundedRectangle(cornerRadius: Tokens.radius)
                        .stroke(aktiv ? Color.feldRand : Color.randHover)
                }
            }
            .opacity(configuration.isPressed ? 0.88 : (!aktiv && art != .zweit ? Tokens.deckkraftInaktiv : 1))
            .contentShape(Rectangle())
    }

    private var vordergrund: Color {
        switch art {
        case .haupt, .gefahr: return .knopfText
        case .zweit: return aktiv ? .text : .leise
        }
    }

    private var hintergrund: Color {
        switch art {
        case .haupt: return .knopf
        case .zweit: return .clear
        case .gefahr: return .gefahr
        }
    }
}

extension ButtonStyle where Self == Knopfstil {
    static var haupt: Knopfstil { Knopfstil(art: .haupt) }
    static var zweit: Knopfstil { Knopfstil(art: .zweit) }
    static var gefahr: Knopfstil { Knopfstil(art: .gefahr) }
}

extension View {
    /// Passphrase input (BA-23/T02): no autocorrection, suggestions or capitalisation, and the
    /// content is redacted in snapshots. Third-party keyboards are refused app-wide (AppDelegate).
    func passphraseEingabe() -> some View {
        textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .privacySensitive()
    }
}

/// `.feld`: label, input, info line.
struct Feld<Eingabe: View>: View {
    let titel: String
    var info: String?
    var infoFarbe: Color = .leise
    var ungueltig = false
    @ViewBuilder let eingabe: () -> Eingabe

    var body: some View {
        VStack(alignment: .leading, spacing: 4.8) {
            Text(titel).font(.body.weight(.semibold))
            eingabe()
                .padding(.horizontal, Tokens.feldPolsterWaagrecht)
                .padding(.vertical, Tokens.feldPolsterSenkrecht)
                .frame(minHeight: Tokens.tippflaeche)
                .background(Color.flaeche, in: RoundedRectangle(cornerRadius: Tokens.radius))
                .overlay(RoundedRectangle(cornerRadius: Tokens.radius)
                    .stroke(ungueltig ? Color.gefahr : Color.feldRand))
            if let info {
                Text(info).font(.info).foregroundStyle(infoFarbe)
            }
        }
    }
}

/// `.marke`: contact state / device type badge.
struct Marke: View {
    enum Ton { case neutral, gut, gefahr }
    let text: String
    var ton: Ton = .neutral

    var body: some View {
        Text(text)
            .font(.marke).lineLimit(1)
            .padding(.horizontal, 8.8).padding(.vertical, 1.6)
            .foregroundStyle(farbe)
            .overlay(Capsule().stroke(ton == .neutral ? Color.feldRand : farbe))
    }

    private var farbe: Color {
        switch ton {
        case .neutral: return .leise
        case .gut: return .gut
        case .gefahr: return .gefahr
        }
    }
}

/// Error line (`.fehlertext`, role=alert).
struct Fehlerzeile: View {
    let text: String?
    var body: some View {
        if let text, !text.isEmpty {
            Text(text).font(.info).foregroundStyle(Color.gefahr)
                .accessibilityAddTraits(.updatesFrequently)
                .accessibilityIdentifier("fehler")
        }
    }
}

/// Loading indicator (D-34, AE-18): spinner with text in a small floating capsule. Appears only
/// after 0.3 s so quick local reloads do not flicker, and never shifts the content.
struct LadeAnzeige: View {
    var text = "Wird geladen …"
    @State private var sichtbar = false

    var body: some View {
        HStack(spacing: Tokens.Abstand.s) {
            ProgressView()
            Text(text).font(.info).foregroundStyle(Color.leise)
        }
        .padding(.horizontal, Tokens.Abstand.m)
        .padding(.vertical, Tokens.Abstand.s)
        .background(.bar, in: Capsule())
        .opacity(sichtbar ? 1 : 0)
        .task {
            try? await Task.sleep(for: .milliseconds(300))
            withAnimation { sichtbar = true }
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("lade-anzeige")
    }
}

extension View {
    /// `LadeAnzeige` at the top of the screen while `laedt`.
    func ladeAnzeige(_ laedt: Bool, text: String = "Wird geladen …") -> some View {
        overlay(alignment: .top) {
            if laedt { LadeAnzeige(text: text).padding(.top, Tokens.Abstand.s) }
        }
    }
}
