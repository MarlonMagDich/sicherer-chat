import Foundation
import Klient

/// One warning of the banner at the chat top (AE-20); `text` is the detail behind „i“.
public struct Chatwarnung: Equatable, Identifiable, Sendable {
    public let id: String
    public let titel: String
    public let text: String
}

public enum Chatwarnungen {
    /// Warnings of a chat: contact device not confirmed as the real app, members without
    /// screenshot protection.
    public static func liste(istGruppe: Bool, titel: String, stufe: Geraetestufe?, ohneSchutz: [String]) -> [Chatwarnung] {
        var w: [Chatwarnung] = []
        if !istGruppe && stufe == .warnung {
            w.append(Chatwarnung(
                id: "geraet", titel: "Gerät mit Warnung",
                text: "Mindestens ein Gerät von \(titel) konnte nicht als unveränderte App bestätigt werden – etwa ein gejailbreaktes oder gerootetes Gerät. Nachrichten bleiben verschlüsselt, aber auf so einem Gerät kann die Verschlüsselung umgangen werden."))
        }
        if !ohneSchutz.isEmpty {
            w.append(istGruppe
                ? Chatwarnung(
                    id: "bildschirmschutz", titel: "Ohne Screenshot-Schutz: \(ohneSchutz.joined(separator: ", "))",
                    text: "Bei diesen Mitgliedern ist der Bildschirmschutz aus. Was in dieser Gruppe steht, kann dort per Screenshot oder Bildschirmaufnahme gespeichert werden. Screenshots werden dir als Hinweis im Chat angezeigt (ab Android 14 und auf dem iPhone).")
                : Chatwarnung(
                    id: "bildschirmschutz", titel: "Dein Kontakt hat keinen Screenshot-Schutz",
                    text: "Bei \(titel) ist der Bildschirmschutz aus. Was du schreibst, kann dort per Screenshot oder Bildschirmaufnahme gespeichert werden. Screenshots werden dir als Hinweis im Chat angezeigt (ab Android 14 und auf dem iPhone)."))
        }
        return w
    }
}
