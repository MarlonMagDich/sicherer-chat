package de.marlonmagdich.chat.logik

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import uniffi.klient.Vorschlag
import uniffi.klient.passphraseErzeugen

/**
 * New passphrase or emergency passphrase in the settings (AE-19): only generated ones, regenerate
 * as often as wanted, then the same recall check as in registration ([Abfrage]).
 */
class PassphraseWahl(private val erzeugen: () -> Vorschlag = { passphraseErzeugen() }) {
    var vorschlag: Vorschlag by mutableStateOf(erzeugen())
        private set
    var abfrage: Abfrage? by mutableStateOf(null)
        private set
    val antworten = mutableStateMapOf<Int, String>()

    /** „Neue Wörter erzeugen“: unlimited, drops a started recall check. */
    fun neuErzeugen() {
        vorschlag = erzeugen()
        abfrage = null
        antworten.clear()
    }

    /** „Weiter“: fresh questions for the current words. */
    fun zurAbfrage() {
        abfrage = Abfrage(vorschlag)
        antworten.clear()
    }

    /** „Wörter noch einmal zeigen“. */
    fun zurueck() {
        abfrage = null
    }

    val abfrageVollstaendig: Boolean
        get() = abfrage?.fragen?.all { (antworten[it.id] ?: "").isNotBlank() } ?: false

    val bestanden: Boolean get() = abfrage?.bestanden(antworten) ?: false

    companion object {
        const val FALSCH = "Mindestens eine Antwort stimmt nicht. Schau dir die Wörter noch einmal an und speichere sie sicher."
    }
}
