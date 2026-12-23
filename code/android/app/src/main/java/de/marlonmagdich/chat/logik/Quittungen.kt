package de.marlonmagdich.chat.logik

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import uniffi.klient.Klient
import uniffi.klient.Quittungseinstellung

/** Texts of the setting „Lesebestätigungen“ (AE-23, group hint AU-41). */
object Quittungstexte {
    const val TITEL = "Lesebestätigungen"
    const val GLOBAL = "Zeigt, ob eine Nachricht gelesen wurde und wer gerade tippt. Gilt für alle Chats ohne eigene Einstellung und auf allen deinen Geräten."
    const val EINZELN = "Wenn eine Seite sie ausschaltet, sieht keiner sie."
    const val GRUPPE = "In Gruppen gehen Lesebestätigungen und „tippt“ verschlüsselt an alle Mitglieder gemeinsam – das ist viel schneller als einzeln an jedes. Wer sie ausschaltet, sendet keine und sieht die der anderen nicht; die anderen sehen sich weiter gegenseitig."
    const val PARTNER_AUS = "Dein Kontakt hat Lesebestätigungen ausgeschaltet. Deshalb seht ihr beide keine."

    /** Choices of one chat: follow the global switch, on, off. */
    fun wahl(standard: Boolean): List<Pair<Boolean?, String>> =
        listOf(null to if (standard) "Standard (an)" else "Standard (aus)", true to "An", false to "Aus")
}

/** Read receipts of one chat or group (AE-23): own choice or the global switch. */
class Chatquittungen(private val klient: Klient, private val gruppe: String) {
    var einstellung: Quittungseinstellung? by mutableStateOf(null)
        private set
    var standard by mutableStateOf(true)
        private set
    var laeuft by mutableStateOf(false)
        private set
    var fehler: String? by mutableStateOf(null)
        private set

    /** Counts started reads and finished writes: only a read that is still the latest may show its result. */
    private var stand = 0

    /** A read was dropped because of a write; [setzen] repeats it (the contact's side may have changed). */
    private var nachladen = false
    private var offen = 0

    suspend fun laden() = lesen(schreibfehler = null)

    /** [schreibfehler]: error of the save that repeats this read; stays visible while the read is the latest. */
    private suspend fun lesen(schreibfehler: String?) {
        val meiner = ++stand
        offen++
        try {
            var global = standard
            var neu = einstellung
            val f = fehlerVon {
                global = klient.quittungen()
                neu = klient.chatQuittungen(gruppe)
            }
            if (laeuft) nachladen = true
            if (laeuft || meiner != stand) return
            if (f == null) {
                standard = global
                einstellung = neu
            }
            fehler = schreibfehler ?: f
        } finally {
            offen--
        }
    }

    /** `null` follows the global switch. Shows the new choice at once and reverts it on failure. */
    suspend fun setzen(wahl: Boolean?) {
        val vorher = einstellung ?: return
        if (laeuft || wahl == vorher.eigeneWahl) return
        laeuft = true
        try {
            einstellung = vorher.copy(an = wahl ?: standard, eigeneWahl = wahl)
            fehler = fehlerVon { klient.chatQuittungenSetzen(gruppe, wahl) }
            if (fehler != null) einstellung = vorher
        } finally {
            laeuft = false
            stand++
        }
        if (!nachladen && offen == 0) return
        nachladen = false
        lesen(schreibfehler = fehler)
    }
}
