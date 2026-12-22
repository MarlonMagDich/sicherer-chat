package de.marlonmagdich.chat.logik

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CancellationException
import uniffi.klient.Klient

/** Notification sound (BA-30, AE-21). Stored by [name]. */
enum class Benachrichtigungston(val text: String) {
    EIGEN("Eigener Ton"),
    STANDARD("Standardton"),
    AUS("Kein Ton"),
}

/**
 * Notification settings of this device (BA-30, AE-21): on/off, sound and vibration. Device-local
 * like [de.marlonmagdich.chat.dienste.Geraeteeinstellungen] (private SharedPreferences, no
 * backup). Observable for Compose; loaded once per process ([laden] in `Anwendung`).
 */
object Benachrichtigungen {
    private const val SPEICHER = "benachrichtigungen"
    private const val AN = "an"
    private const val TON = "ton"
    private const val VIBRATION = "vibration"

    /** Prefix of all notification channels of the app (also the legacy channel id). */
    const val KANAL_PRAEFIX = "nachrichten"

    var an by mutableStateOf(true)
        private set
    var ton by mutableStateOf(Benachrichtigungston.EIGEN)
        private set
    var vibration by mutableStateOf(true)
        private set

    fun laden(c: Context) {
        val p = c.getSharedPreferences(SPEICHER, Context.MODE_PRIVATE)
        an = p.getBoolean(AN, true)
        ton = Benachrichtigungston.entries.firstOrNull { it.name == p.getString(TON, null) } ?: Benachrichtigungston.EIGEN
        vibration = p.getBoolean(VIBRATION, true)
    }

    fun anSetzen(c: Context, wert: Boolean) {
        an = wert
        c.getSharedPreferences(SPEICHER, Context.MODE_PRIVATE).edit().putBoolean(AN, wert).apply()
    }

    fun tonSetzen(c: Context, wert: Benachrichtigungston) {
        ton = wert
        c.getSharedPreferences(SPEICHER, Context.MODE_PRIVATE).edit().putString(TON, wert.name).apply()
    }

    fun vibrationSetzen(c: Context, wert: Boolean) {
        vibration = wert
        c.getSharedPreferences(SPEICHER, Context.MODE_PRIVATE).edit().putBoolean(VIBRATION, wert).apply()
    }

    /**
     * Channel id for a sound/vibration combination: a channel's sound and vibration cannot change
     * after creation, so every combination gets its own channel (e.g. `nachrichten_eigen_v1`).
     */
    fun kanal(ton: Benachrichtigungston = this.ton, vibration: Boolean = this.vibration): String =
        "${KANAL_PRAEFIX}_${ton.name.lowercase()}_${if (vibration) "v1" else "v0"}"

    /** Channels to delete when [aktuell] is used: all other app channels, including the legacy one. */
    fun veraltet(vorhanden: List<String>, aktuell: String): List<String> =
        vorhanden.filter { it.startsWith(KANAL_PRAEFIX) && it != aktuell }

    /** Sound resource name under `res/raw` for [Benachrichtigungston.EIGEN]. */
    const val EIGENER_TON = "benachrichtigung"

    /** Sound URI of a channel: own sound, system default (`null` = default) or none. */
    sealed interface Klang {
        data class Datei(val uri: String) : Klang
        data object Standard : Klang
        data object Stumm : Klang
    }

    fun klang(paket: String, ton: Benachrichtigungston = this.ton): Klang = when (ton) {
        Benachrichtigungston.EIGEN -> Klang.Datei("android.resource://$paket/raw/$EIGENER_TON")
        Benachrichtigungston.STANDARD -> Klang.Standard
        Benachrichtigungston.AUS -> Klang.Stumm
    }

    /** For tests only. */
    internal fun zuruecksetzen(c: Context) {
        c.getSharedPreferences(SPEICHER, Context.MODE_PRIVATE).edit().clear().commit()
        laden(c)
    }

    const val HILFE = "Benachrichtigungen zeigen nie Absender oder Inhalt, nur „Neue Nachricht“. Stummgeschaltete Chats wecken dein Gerät nicht."
    const val BLOCKIERT = "Android blockiert Benachrichtigungen für mmd. chat. Erlaube sie in den Android-Einstellungen, sonst erfährst du von neuen Nachrichten erst beim nächsten Öffnen."
    const val OHNE_GOOGLE = "Google stellt auf diesem Gerät gerade keine Benachrichtigungen bereit. Prüfe die Internetverbindung und ob die Google-Dienste eingeschaltet sind. Bis dahin siehst du neue Nachrichten erst beim nächsten Öffnen."
    const val ANMELDUNG_FEHLT = "Dieses Gerät ist beim Server noch nicht für Benachrichtigungen angemeldet. Die App versucht es bei jedem Öffnen erneut. Bis dahin siehst du neue Nachrichten erst beim nächsten Öffnen."
    const val AUS_TEXT = "Ausgeschaltet: Dieses Gerät wird bei neuen Nachrichten nicht mehr geweckt. Neue Nachrichten siehst du beim nächsten Öffnen."
}

/** „Stummschalten“ of one chat or group (BA-30): synced to own devices, the server stops waking for it. */
class Stummschaltung(private val klient: Klient, private val gruppe: String) {
    var an by mutableStateOf(false)
        private set
    var laeuft by mutableStateOf(false)
        private set
    var fehler: String? by mutableStateOf(null)
        private set

    suspend fun laden() {
        try {
            an = gruppe in klient.stummeChats()
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            // Keep the last known state; toggling shows errors.
        }
    }

    suspend fun setzen(wert: Boolean) {
        if (laeuft) return
        laeuft = true
        fehler = fehlerVon("Das hat nicht geklappt. Bitte versuche es noch einmal.") { klient.chatStummSetzen(gruppe, wert) }
        if (fehler == null) an = wert
        laeuft = false
    }
}
