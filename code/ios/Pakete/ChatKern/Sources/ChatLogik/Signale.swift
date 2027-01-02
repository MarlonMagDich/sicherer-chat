import Foundation
import Klient

/// Which input changes reach the core as typing signal (AE-23): every change between empty and
/// filled at once, further typing at most once per second. The core throttles what goes out.
public struct Tippdrossel: Sendable {
    public static let abstand: Duration = .seconds(1)
    /// Monotonic: a changed device clock does not hold signals back.
    private var zuletzt: (tippt: Bool, zeit: ContinuousClock.Instant)?

    public init() {}

    public mutating func faellig(tippt: Bool, jetzt: ContinuousClock.Instant = .now) -> Bool {
        if let z = zuletzt {
            if z.tippt == tippt && (!tippt || jetzt - z.zeit < Self.abstand) { return false }
        } else if !tippt {
            return false
        }
        zuletzt = (tippt, jetzt)
        return true
    }
}

/// Ticks under an own message (AE-23).
public enum Sendeanzeige: Equatable, Sendable {
    case sendet, gesendet, gelesen, fehler

    /// nil for received messages and system lines.
    public init?(_ n: NachrichtAnsicht) {
        switch n.sendestatus {
        case .sendet: self = .sendet
        case .gesendet: self = .gesendet
        case .gelesen: self = .gelesen
        case .fehler: self = .fehler
        case nil: return nil
        }
    }

    /// Spoken text (VoiceOver); `fehler` is also shown.
    public var text: String {
        switch self {
        case .sendet: return "Wird gesendet"
        case .gesendet: return "Gesendet"
        case .gelesen: return "Gelesen"
        case .fehler: return "Nicht gesendet"
        }
    }

    /// The bubble pulses until the message is out.
    public var pulsiert: Bool { self == .sendet }
}

/// Whether the history follows its end (AE-27, D-47): new messages and the typing bubble move it
/// only if the user was at the end; opening the chat and sending always do.
public struct Verlaufsende: Equatable, Sendable {
    /// Closer than this (points) still counts as „at the end“.
    public static let spiel = 48.0
    public private(set) var folgt = true
    private var letzterVersatz: Double?
    private var letzterAbstand = 0.0
    /// The user scrolled up since the last move to the end, even if only within `spiel`.
    private var zurueck = false
    private var letzterInhalt: Double?

    public init() {}

    /// Layout after a scroll or a change: `versatz` = how far the history is scrolled down,
    /// `abstand` = points below the visible part. New content alone keeps `versatz`, so it never
    /// ends the following; scrolling down (also by the app) ends it neither.
    /// `inhalt` = height of the whole history. Returns true if it grew below the visible part (sender
    /// names becoming buttons, a second line in the typing bubble) and the view should move to the end.
    public mutating func lage(versatz: Double, abstand: Double, inhalt: Double) -> Bool {
        let vorher = letzterVersatz ?? versatz
        // Rows that get their real height shift the history too: no scrolling by the user.
        let gleich = abs(inhalt - (letzterInhalt ?? inhalt)) <= 0.5
        let gewachsen = inhalt > (letzterInhalt ?? inhalt) + 0.5 && abstand > letzterAbstand + 0.5
        letzterVersatz = versatz
        letzterAbstand = abstand
        letzterInhalt = inhalt
        if versatz < vorher - 0.5, gleich { zurueck = true }
        if abs(versatz - vorher) > 0.5 {
            if abstand <= Self.spiel {
                folgt = true
            } else if versatz < vorher, gleich {
                folgt = false
            }
        }
        return folgt && gewachsen && versatz >= vorher - 0.5
    }

    public mutating func gesendet() { folgt = true }

    /// The view moves to the end now.
    public mutating func nachgezogen() { zurueck = false }

    /// The move did not arrive: try again? Never against the user, whose drag (also the one that
    /// closes the keyboard) it would interrupt.
    public var verfehlt: Bool { folgt && !zurueck && abs(letzterAbstand) > 1 }

    /// Checks after a move to the end whether it arrived.
    public static let pruefungen = 6

    /// Moves again whenever a check finds the end missed, also by a late layout change after arriving;
    /// ends when the task is cancelled.
    @MainActor
    public static func nachfassen(
        pruefungen: Int = Verlaufsende.pruefungen,
        pause: @MainActor () async -> Void = { try? await Task.sleep(for: .milliseconds(300)) },
        verfehlt: @MainActor () -> Bool,
        ziehen: @MainActor () -> Void
    ) async {
        for _ in 0..<pruefungen {
            if Task.isCancelled { return }
            if verfehlt() { ziehen() }
            await pause()
        }
    }
}

/// Typing bubble (AE-27): three dots floating up one after the other.
public enum Tipppunkte {
    public static let anzahl = 3
    /// One round of all dots, seconds.
    public static let dauer = 1.2
    /// The signal ends just before the message is there: the bubble waits this long before it goes.
    public static let nachlauf: Duration = .milliseconds(250)
    /// Share of the round a dot is on its way up and down, and its delay after the previous one.
    private static let weg = 0.5
    private static let versatz = 0.16

    /// Height of dot `i` from 0 (rest) to 1, `sekunden` after the start.
    public static func hoehe(nach sekunden: Double, punkt i: Int) -> Double {
        let p = sekunden / dauer - Double(i) * versatz
        let phase = p - p.rounded(.down)
        return phase >= weg ? 0 : (1 - cos(2 * .pi * phase / weg)) / 2
    }
}

/// Pulsing of unsent bubbles and skeleton tiles; with „Bewegung reduzieren“ one fixed opacity.
public enum Pulsieren {
    public static let hell = 1.0
    public static let dunkel = 0.45
    public static let ruhend = 0.65
    /// One direction (light → dark), seconds.
    public static let dauer = 0.8

    /// Opacity to go to: repeatedly to `dunkel` and back while pulsing, else once.
    public static func ziel(an: Bool, ruhig: Bool) -> Double {
        guard an else { return hell }
        return ruhig ? ruhend : dunkel
    }

    /// Opacity while pulsing, `sekunden` after its start: smoothly from `hell` to `dunkel` and back.
    public static func deckkraft(nach sekunden: Double) -> Double {
        hell - (hell - dunkel) * (1 - cos(.pi * max(0, sekunden) / dauer)) / 2
    }
}

/// Skeleton shown while content loads (AE-23): the tiles that are about to appear, pulsing.
public enum Geruestart: Sendable {
    /// Rows of a list (chats, contacts, messages to choose from).
    case zeilen
    /// Cards (devices, requests, contact detail, settings).
    case karten
    /// Message bubbles, alternating sides.
    case blasen

    /// One entry per tile: widths of its lines relative to the tile.
    public var kacheln: [[Double]] {
        switch self {
        case .zeilen: return [[0.45, 0.8], [0.3, 0.6], [0.55, 0.7], [0.4, 0.75]]
        case .karten: return [[0.4, 0.95, 0.7], [0.5, 0.9, 0.55], [0.35, 0.95, 0.8]]
        case .blasen: return [[0.6], [0.45], [0.7], [0.35], [0.55]]
        }
    }

    /// Spoken text of the whole skeleton (VoiceOver).
    public static let text = "Wird geladen"
}
