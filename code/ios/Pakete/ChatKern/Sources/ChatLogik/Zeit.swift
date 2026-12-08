import Foundation

/// German date/time texts of the web client (de-DE).
public enum Zeit {
    static let deutsch = Locale(identifier: "de_DE")

    private static func format(_ muster: String) -> DateFormatter {
        let f = DateFormatter()
        f.locale = deutsch
        f.dateFormat = muster
        return f
    }

    private static let uhrFormat = format("HH:mm")
    private static let kurzFormat = format("dd.MM.yy")
    private static let tagFormat = format("dd.MM.yyyy")
    private static let langFormat = format("EEEE, d. MMMM yyyy")
    private static let tagMonatFormat = format("d. MMMM")
    private static let meldeFormat = format("dd.MM., HH:mm")
    private static let wochentagUhrFormat = format("EEE, HH:mm")

    public static func datum(ms: UInt64) -> Date { Date(timeIntervalSince1970: Double(ms) / 1000) }

    /// „14:05“.
    public static func uhr(_ d: Date?) -> String { d.map { uhrFormat.string(from: $0) } ?? "" }
    public static func uhr(ms: UInt64) -> String { uhr(datum(ms: ms)) }

    /// Chat list: today „HH:MM“, else „DD.MM.YY“.
    public static func liste(ms: UInt64, jetzt: Date = Date(), kalender: Calendar = .current) -> String {
        let d = datum(ms: ms)
        return kalender.isDate(d, inSameDayAs: jetzt) ? uhrFormat.string(from: d) : kurzFormat.string(from: d)
    }

    /// Date separator in a chat: „Heute“, „Gestern“, „Montag, 7. Dezember 2026“.
    public static func trenner(ms: UInt64, jetzt: Date = Date(), kalender: Calendar = .current) -> String {
        let d = datum(ms: ms)
        if kalender.isDate(d, inSameDayAs: jetzt) { return "Heute" }
        if let gestern = kalender.date(byAdding: .day, value: -1, to: jetzt), kalender.isDate(d, inSameDayAs: gestern) {
            return "Gestern"
        }
        return langFormat.string(from: d)
    }

    /// „7. Dezember“.
    public static func tagMonat(ms: UInt64) -> String { tagMonatFormat.string(from: datum(ms: ms)) }
    /// „07.12.2026“.
    public static func tag(_ d: Date) -> String { tagFormat.string(from: d) }
    /// „07.12., 14:05“.
    public static func melde(ms: UInt64) -> String { meldeFormat.string(from: datum(ms: ms)) }
    /// „Mo., 14:05“.
    public static func wochentagUhr(_ d: Date) -> String { wochentagUhrFormat.string(from: d) }

    /// Calendar day of a day number (days since 1970-01-01 UTC, as `Einladung.ablaufTag`).
    public static func ausTag(_ tag: Int64) -> Date { Date(timeIntervalSince1970: Double(tag) * 86_400) }
}
