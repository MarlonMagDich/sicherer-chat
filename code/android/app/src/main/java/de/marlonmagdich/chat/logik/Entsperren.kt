package de.marlonmagdich.chat.logik

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CancellationException
import uniffi.klient.Einstellungen
import uniffi.klient.Entsperrart
import uniffi.klient.Entsperrweg
import uniffi.klient.FehlversucheAnsicht
import uniffi.klient.Klient
import uniffi.klient.Sperrzeit
import kotlin.math.ceil

/** Lock screen: biometrics (device key), passkey (PRF) or passphrase; waiting time after failed attempts. */
class Entsperren(private val klient: Klient) {
    enum class Weg { GERAET, PASSKEY, PASSPHRASE }

    var passphrase by mutableStateOf("")
    var wege: List<Entsperrweg> by mutableStateOf(emptyList())
        private set
    var laeuft by mutableStateOf(false)
        private set
    var fehler: String? by mutableStateOf(null)
        private set
    /** Unlocked; the screen shows „Chats werden geöffnet …“ until the app switches (FE-02). */
    var geoeffnet by mutableStateOf(false)
        private set
    var versuche: FehlversucheAnsicht? by mutableStateOf(null)
        private set
    /** Until when (epoch ms) the core refuses attempts. */
    var wartenBisMs: Long? by mutableStateOf(null)
        private set

    init {
        laden()
    }

    val mitGeraet: Boolean get() = wege.any { it.art == Entsperrart.PLATTFORM }
    val mitPasskey: Boolean get() = wege.any { it.art == Entsperrart.PASSKEY }

    fun laden() {
        wege = versuch { klient.entsperrwege() } ?: emptyList()
        val v = klient.fehlversuche()
        versuche = v
        wartenBisMs = if (v.wartenMs > 0uL) System.currentTimeMillis() + v.wartenMs.toLong() else null
    }

    fun wartet(jetzt: Long = System.currentTimeMillis()): Boolean = (wartenBisMs ?: 0) > jetzt

    private var gefragt = false

    /**
     * Whether to show the biometric prompt by itself now (AE-23): once per lock screen, only when
     * set up, and not right after the user locked the app.
     */
    fun startabfrage(selbstGesperrt: Boolean): Boolean {
        if (gefragt || selbstGesperrt || !mitGeraet || laeuft || geoeffnet || wartet()) return false
        gefragt = true
        return true
    }

    /** Really left the app: ask again on return. */
    fun verlassen() {
        if (!laeuft) gefragt = false
    }

    /** „Bitte warte noch 30 Sekunden.“ */
    fun warteText(jetzt: Long = System.currentTimeMillis()): String? = warteText(wartenBisMs, jetzt)

    /** One unlock attempt; true when the store is open. */
    suspend fun versuchen(weg: Weg): Boolean {
        if (laeuft || geoeffnet || wartet()) return false
        if (weg == Weg.PASSPHRASE && passphrase.isEmpty()) return false
        laeuft = true
        fehler = null
        try {
            when (weg) {
                Weg.GERAET -> klient.entsperrenMitGeraet()
                Weg.PASSKEY -> klient.entsperrenMitPasskey()
                Weg.PASSPHRASE -> klient.entsperrenMitPassphrase(passphrase)
            }
            passphrase = ""
            geoeffnet = true
            return true
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            val t = Fehlertext.von(e, "Entsperren nicht möglich. Bitte erneut versuchen.")
            // A cancelled biometric prompt is no error worth showing.
            fehler = if (t == "Entsperren abgebrochen.") null else t
            if (weg == Weg.PASSPHRASE) passphrase = ""
            laden()
            return false
        } finally {
            laeuft = false
        }
    }

    companion object {
        fun warteText(bisMs: Long?, jetzt: Long): String? {
            if (bisMs == null || bisMs <= jetzt) return null
            val s = ceil((bisMs - jetzt) / 1000.0).toInt()
            if (s < 60) return if (s == 1) "Bitte warte noch 1 Sekunde." else "Bitte warte noch $s Sekunden."
            val m = (s + 59) / 60
            return if (m == 1) "Bitte warte noch 1 Minute." else "Bitte warte noch $m Minuten."
        }
    }
}

/** Unlock ways in the settings: add biometrics / passkey, remove, auto-lock. */
class Entsperrwege(private val klient: Klient) {
    var wege: List<Entsperrweg> by mutableStateOf(emptyList())
        private set
    var einstellungen: Einstellungen? by mutableStateOf(null)
        private set
    var laeuft by mutableStateOf(false)
        private set
    var fehler: String? by mutableStateOf(null)
        private set
    var meldung: String? by mutableStateOf(null)
        private set

    val mitGeraet: Boolean get() = wege.any { it.art == Entsperrart.PLATTFORM }

    suspend fun laden() {
        wege = versuch { klient.entsperrwege() } ?: emptyList()
        einstellungen = versuch { klient.einstellungen() }
    }

    suspend fun sperrzeitSetzen(s: Sperrzeit) {
        val e = einstellungen?.copy(sperrzeit = s) ?: return
        try {
            klient.einstellungenSetzen(e)
            einstellungen = e
        } catch (x: CancellationException) {
            throw x
        } catch (x: Exception) {
            fehler = Fehlertext.von(x)
        }
    }

    /**
     * `freigabe` asks the system for biometrics first (AE-17: a first scan at setup, not at the
     * first unlock); it returns null when granted, "" when cancelled and a German error otherwise.
     */
    suspend fun geraetEinrichten(freigabe: suspend () -> String?) {
        if (laeuft) return
        fehler = null
        meldung = null
        laeuft = true
        val antwort = freigabe()
        laeuft = false
        if (antwort != null) {
            fehler = antwort.ifEmpty { null }
            return
        }
        ausfuehren("Entsperren mit Fingerabdruck/Gesicht ist eingerichtet.") { klient.geraetEinrichten() }
    }

    suspend fun passkeyHinzufuegen() {
        ausfuehren("Der Passkey ist eingerichtet.") { klient.passkeyHinzufuegen("Passkey") }
    }

    suspend fun entfernen(w: Entsperrweg) {
        ausfuehren("Entfernt.") { klient.entsperrwegEntfernen(w.id) }
    }

    private suspend fun ausfuehren(erfolg: String, arbeit: suspend () -> Unit) {
        if (laeuft) return
        laeuft = true
        fehler = null
        meldung = null
        try {
            arbeit()
            meldung = erfolg
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            val t = Fehlertext.von(e)
            fehler = if (t == "Entsperren abgebrochen.") null else t
        } finally {
            laeuft = false
        }
        laden()
    }

    companion object {
        val SPERRZEITEN = listOf(
            Sperrzeit.SOFORT to "Sofort", Sperrzeit.MINUTE1 to "1 Minute",
            Sperrzeit.MINUTEN5 to "5 Minuten", Sperrzeit.MINUTEN15 to "15 Minuten",
        )

        /** Label of a way in the list. */
        fun name(w: Entsperrweg): String = when (w.art) {
            Entsperrart.PASSPHRASE -> "Passphrase"
            Entsperrart.PLATTFORM -> "Fingerabdruck/Gesicht"
            Entsperrart.PASSKEY -> w.name.ifEmpty { "Passkey" }
            Entsperrart.NOTFALL -> "Notfall-Passphrase"
        }
    }
}
