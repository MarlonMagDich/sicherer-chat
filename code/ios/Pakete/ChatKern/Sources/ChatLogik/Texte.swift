import Foundation
import Klient

/// Shared German texts derived from core values (web/src/lib ports).
public enum Texte {
    public static func zustand(_ z: Kontaktzustand) -> String {
        switch z {
        case .verifiziert: return "Verifiziert"
        case .unverifiziert: return "Nicht verifiziert"
        case .schluesselGeaendert: return "Schlüssel geändert"
        }
    }

    /// Typing indicator in the chat header: „tippt…“, in groups with the names; nil = nobody.
    public static func tippt(_ namen: [String], gruppe: Bool) -> String? {
        if namen.isEmpty { return nil }
        if !gruppe { return "tippt…" }
        switch namen.count {
        case 1: return "\(namen[0]) tippt…"
        case 2: return "\(namen[0]) und \(namen[1]) tippen…"
        default: return "\(namen.count) Personen tippen…"
        }
    }

    /// „{n} B“ / „{n} KB“ / „{n,n} MB“.
    public static func groesse(_ bytes: UInt64) -> String {
        if bytes < 1024 { return "\(bytes) B" }
        if bytes < 1024 * 1024 { return "\(bytes / 1024) KB" }
        let mb = Double(bytes) / (1024 * 1024)
        let f = NumberFormatter()
        f.locale = Locale(identifier: "de_DE")
        f.minimumFractionDigits = 1
        f.maximumFractionDigits = 1
        return "\(f.string(from: NSNumber(value: mb)) ?? String(format: "%.1f", mb)) MB"
    }

    public static let maxDatei: UInt64 = 25 * 1024 * 1024
    public static let maxText = 4000
    public static let maxMitglieder = 50
    public static let maxGruppenname = 60

    /// nil if the file may be sent, else the German reason.
    public static func dateiPruefen(_ groesse: UInt64) -> String? {
        if groesse == 0 { return "Die Datei ist leer." }
        if groesse > maxDatei {
            return "Die Datei ist zu groß (\(Self.groesse(groesse))). Erlaubt sind höchstens 25 MB."
        }
        return nil
    }

    public static func istBild(_ typ: String) -> Bool { typ.hasPrefix("image/") }

    /// Longest voice message in seconds (R-36).
    public static let maxSprache = 300

    /// „0:42“, „4:05“ (minutes:seconds).
    public static func dauer(_ sekunden: Int) -> String {
        let s = max(0, sekunden)
        return "\(s / 60):" + String(format: "%02d", s % 60)
    }

    /// Recording line: „0:42 · noch 4:18“.
    public static func aufnahme(_ sekunden: Int) -> String {
        "\(dauer(sekunden)) · noch \(dauer(maxSprache - sekunden))"
    }

    /// Chat list preview line.
    public static func vorschau(_ c: Chatzeile) -> String {
        if c.beendet { return c.art == .gruppe ? "Nicht mehr Mitglied" : "Chat beendet" }
        guard let n = c.letzte else { return "Noch keine Nachrichten" }
        if n.system { return n.text }
        let praefix = n.eigen ? "Du: " : (c.art == .gruppe ? "\(n.absender ?? "Unbekannt"): " : "")
        let inhalt: String
        if n.einmal {
            inhalt = "Einmal-Nachricht"
        } else if n.unbekannt {
            inhalt = "Nachricht einer neueren App-Version"
        } else if let d = n.datei, n.text.isEmpty {
            if let s = d.dauer {
                inhalt = "Sprachnachricht (\(dauer(Int(s))))"
            } else {
                inhalt = istBild(d.typ) ? "Bild" : "Datei: \(d.name)"
            }
        } else {
            inhalt = n.text
        }
        let zusammen = inhalt.split(whereSeparator: \.isWhitespace).joined(separator: " ")
        return praefix + zusammen
    }

    /// „Gerät mit Warnung“ / „App (geprüft)“ (core text, BA-21).
    public static func geraetestufe(_ s: Geraetestufe) -> String { geraetestufeText(stufe: s) }

    /// Self-destruct choices (hours → ms) incl. the current value.
    public static func wahl(_ werte: [UInt64], aktuell: UInt64) -> [UInt64] {
        werte.contains(aktuell) ? werte : (werte + [aktuell]).sorted()
    }
}

/// Lines of „Status-Details“ on the troubleshooting screen (D-34).
public enum TorAnzeige {
    public static func ursache(_ art: TorFehlerart?) -> String? {
        switch art {
        case .zeitlimit: "Zeitlimit überschritten (90 Sekunden)"
        case .blockiert: "Tor-Netzwerk nicht erreichbar"
        case .start: "Tor ließ sich nicht starten"
        case nil: nil
        }
    }

    public static func details(_ s: TorStatus?) -> [String] {
        guard let s else { return ["Status: unbekannt"] }
        var z = ["Status: \(s.text)", "Fortschritt: \(s.prozent) %"]
        if let u = ursache(s.art) { z.append("Ursache: \(u)") }
        if !s.details.isEmpty { z.append("Meldung: \(s.details)") }
        return z
    }
}
