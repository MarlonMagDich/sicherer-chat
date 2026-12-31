import Foundation
import Klient
import Observation

/// Encrypted place on this device for links that still wait (before registration or unlocking).
public protocol Linkspeicher: Sendable {
    func lesen() -> String?
    func schreiben(_ text: String)
    func loeschen()
}

/// Invite links opened with the app (FE-15). A link is only remembered and later filled in;
/// redeeming always takes a tap of the user. One contact and one registration code can wait at
/// the same time.
@MainActor
@Observable
public final class Einladungslinks {
    public private(set) var kontakt: Einladungslink?
    public private(set) var konto: Einladungslink?
    /// Shown once as an alert.
    public var hinweis: String?

    private let speicher: Linkspeicher?
    private let jetzt: () -> Date
    private static let abgelaufen = "Dieser Einladungslink ist abgelaufen. Bitte deinen Kontakt um einen neuen."

    init(speicher: Linkspeicher?, jetzt: @escaping () -> Date = Date.init) {
        self.speicher = speicher
        self.jetzt = jetzt
    }

    private func gueltig(_ l: Einladungslink) -> Bool { Double(l.ablaufMs) / 1000 > jetzt().timeIntervalSince1970 }

    /// Links remembered before the app was closed; expired ones are dropped.
    func laden() {
        guard let text = speicher?.lesen() else { return }
        text.split(separator: "\n").compactMap { einladungslinkLesen(text: String($0)) }.filter(gueltig).forEach(merken)
        sichern()
    }

    func annehmen(_ text: String) {
        guard let l = einladungslinkLesen(text: text) else {
            if text.contains("#") || text.hasPrefix("mmdchat:") {
                hinweis = "Dieser Einladungslink ist unvollständig. Bitte deinen Kontakt, ihn noch einmal zu schicken."
            }
            return
        }
        guard gueltig(l) else {
            hinweis = Self.abgelaufen
            return
        }
        merken(l)
        sichern()
    }

    /// Hands the contact code to the screen „Per Einladungscode“ and forgets it here.
    public func kontaktNehmen() -> String? {
        guard let l = kontakt else { return nil }
        kontakt = nil
        sichern()
        if gueltig(l) { return l.code }
        hinweis = Self.abgelaufen
        return nil
    }

    /// Drops waiting codes that expired while the app stayed open, also from the storage, and says so.
    public func pruefen() {
        let k = kontakt.flatMap { gueltig($0) ? $0 : nil }, r = konto.flatMap { gueltig($0) ? $0 : nil }
        if k == kontakt, r == konto { return }
        kontakt = k
        konto = r
        sichern()
        hinweis = Self.abgelaufen
    }

    /// The device has an account: a registration invite is of no use any more.
    func kontoVergessen() {
        guard konto != nil else { return }
        konto = nil
        sichern()
    }

    func verwerfen() {
        kontakt = nil
        konto = nil
        speicher?.loeschen()
    }

    private func merken(_ l: Einladungslink) {
        if l.art == .kontakt { kontakt = l } else { konto = l }
    }

    private func sichern() {
        let offen = [kontakt, konto].compactMap { $0 }
        if offen.isEmpty {
            speicher?.loeschen()
        } else {
            speicher?.schreiben(offen.map { einladungslinkBauen(art: $0.art, code: $0.code) }.joined(separator: "\n"))
        }
    }
}
