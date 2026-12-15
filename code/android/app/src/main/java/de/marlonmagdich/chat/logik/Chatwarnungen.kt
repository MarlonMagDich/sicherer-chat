package de.marlonmagdich.chat.logik

import uniffi.klient.Geraetestufe

/** One warning of the banner at the chat top (AE-20); [text] is the detail behind „i“. */
data class Chatwarnung(val id: String, val titel: String, val text: String)

object Chatwarnungen {
    /** Warnings of a chat: contact device not confirmed as the real app, members without screenshot protection. */
    fun liste(istGruppe: Boolean, titel: String, stufe: Geraetestufe?, ohneSchutz: List<String>): List<Chatwarnung> {
        val w = mutableListOf<Chatwarnung>()
        if (!istGruppe && stufe == Geraetestufe.WARNUNG) {
            w += Chatwarnung(
                "geraet", "Gerät mit Warnung",
                "Mindestens ein Gerät von $titel konnte nicht als unveränderte App bestätigt werden – etwa ein gejailbreaktes oder gerootetes Gerät. Nachrichten bleiben verschlüsselt, aber auf so einem Gerät kann die Verschlüsselung umgangen werden.",
            )
        }
        if (ohneSchutz.isNotEmpty()) {
            w += if (istGruppe) {
                Chatwarnung(
                    "bildschirmschutz", "Ohne Screenshot-Schutz: ${ohneSchutz.joinToString(", ")}",
                    "Bei diesen Mitgliedern ist der Bildschirmschutz aus. Was in dieser Gruppe steht, kann dort per Screenshot oder Bildschirmaufnahme gespeichert werden. Screenshots werden dir als Hinweis im Chat angezeigt (ab Android 14 und auf dem iPhone).",
                )
            } else {
                Chatwarnung(
                    "bildschirmschutz", "Dein Kontakt hat keinen Screenshot-Schutz",
                    "Bei $titel ist der Bildschirmschutz aus. Was du schreibst, kann dort per Screenshot oder Bildschirmaufnahme gespeichert werden. Screenshots werden dir als Hinweis im Chat angezeigt (ab Android 14 und auf dem iPhone).",
                )
            }
        }
        return w
    }
}
