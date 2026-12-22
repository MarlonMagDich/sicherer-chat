package de.marlonmagdich.chat.logik

/**
 * Who a screenshot concerns (AE-20): screens report what is shown; on a screenshot an open chat
 * wins („Chat mit …“), otherwise every chat whose row is composed in the shown list.
 * Main thread only (Compose effects and the capture callback on the main executor).
 */
class Sichtbarkeit {
    data class Ziel(val gruppen: List<String>, val beschreibung: String)

    private var chat: Pair<String, String>? = null
    private val zeilen = mutableMapOf<String, String>()
    private var liste = "Kontaktliste"

    fun chatOffen(gruppe: String, titel: String, istGruppe: Boolean) {
        chat = gruppe to chatBeschreibung(titel, istGruppe)
    }

    fun chatZu(gruppe: String) {
        if (chat?.first == gruppe) chat = null
    }

    /** A list row is on screen; [liste] names the list („Chatliste“, „Kontaktliste“). */
    fun zeileSichtbar(gruppe: String, liste: String) {
        zeilen[gruppe] = liste
        this.liste = liste
    }

    fun zeileWeg(gruppe: String) {
        zeilen.remove(gruppe)
    }

    /** Id of the chat on screen. */
    val offenerChat: String? get() = chat?.first

    val ziel: Ziel?
        get() {
            chat?.let { return Ziel(listOf(it.first), it.second) }
            val gruppen = zeilen.filterValues { it == liste }.keys.sorted()
            return if (gruppen.isEmpty()) null else Ziel(gruppen, liste)
        }

    companion object {
        /** „Chat mit anna“ / „Gruppe Familie“. */
        fun chatBeschreibung(titel: String, istGruppe: Boolean) = if (istGruppe) "Gruppe $titel" else "Chat mit $titel"
    }
}
