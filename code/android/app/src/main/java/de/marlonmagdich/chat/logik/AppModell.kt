package de.marlonmagdich.chat.logik

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import uniffi.klient.Attestierung
import uniffi.klient.Beobachter
import uniffi.klient.Klient
import uniffi.klient.Passkeys
import uniffi.klient.Plattformschluessel
import uniffi.klient.TorPhase
import uniffi.klient.TorStatus
import java.io.File

/**
 * Top-level app state (port of the iOS `AppModell`): which screen family is shown and the live
 * core. Screens observe [phase] and the change counters (bumped by the core's [Beobachter]
 * callbacks) to reload. All state is Compose snapshot state and is changed on the main thread.
 */
class AppModell(val konfiguration: Konfiguration, private val bereich: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)) {

    sealed interface Phase {
        /** Core is being opened, Tor bootstraps. */
        data object Start : Phase
        /** No account on this device: register or link to an existing account. */
        data object Willkommen : Phase
        data object Registrieren : Phase
        data object Koppeln : Phase
        /** Store closed: unlock screen. */
        data object Gesperrt : Phase
        /** First start after registration: tutorial. */
        data object Einfuehrung : Phase
        data object Offen : Phase
        /** The core could not be created (e.g. storage error). */
        data class Defekt(val text: String) : Phase
    }

    /** Platform services (null in tests / emulators where unavailable). */
    data class Konfiguration(
        val server: String,
        val onion: String?,
        val verzeichnis: File,
        val plattform: Plattformschluessel? = null,
        val passkeys: Passkeys? = null,
        val attestierung: Attestierung? = null,
    )

    var phase: Phase by mutableStateOf(Phase.Start)
        private set
    var klient: Klient? by mutableStateOf(null)
        private set
    /** Bumped when contacts / any chat changed. */
    var kontakteStand by mutableIntStateOf(0)
        private set
    var chatStand by mutableIntStateOf(0)
        private set
    var zuletztGeaenderterChat: String? by mutableStateOf(null)
        private set
    var tor: TorStatus? by mutableStateOf(null)
        private set
    /** The user closed „Verbindungsprobleme“ for the current failure; a new failure shows it again. */
    var torProblemGeschlossen by mutableStateOf(false)
        private set
    /** A retry is running (button shows progress). */
    var torVersuchLaeuft by mutableStateOf(false)
        private set
    /** Shown once after a remote wipe or account deletion on the welcome screen. */
    var hinweis: String? by mutableStateOf(null)
    /** FCM registration token of this installation, once Firebase handed it over. */
    var pushToken: String? by mutableStateOf(null)
        private set

    /** Google gave no push token at the last try (shown in the settings, retried in the foreground). */
    var pushFehler by mutableStateOf(false)

    /** Token known, but the server registration failed (FE-05). */
    var pushAnmeldungFehlt by mutableStateOf(false)

    /** Tor is still bootstrapping (progress bar above the screens, D-34). */
    val torLaedt: Boolean get() = tor?.let { it.phase == TorPhase.STARTET || it.phase == TorPhase.BLOCKIERT } ?: false

    /** Tor connected (or a local test server without Tor): the lock screen allows unlocking only then. */
    val torBereit: Boolean get() = tor?.let { it.phase == TorPhase.BEREIT || it.phase == TorPhase.AUS } ?: false

    /** „Verbindungsprobleme“: Tor failed or timed out (90 s, core) and the user has not closed it. */
    val torProblemZeigen: Boolean get() = tor?.phase == TorPhase.FEHLER && !torProblemGeschlossen

    /** Opens the core and picks the first screen. */
    fun starten() {
        if (klient != null) return
        try {
            Speicherort.vorbereiten(konfiguration.verzeichnis)
            val k = Klient.neu(
                konfiguration.server, konfiguration.onion, konfiguration.verzeichnis.path,
                konfiguration.plattform, konfiguration.passkeys, Bruecke(this),
            )
            konfiguration.attestierung?.let { k.attestierungSetzen(it) }
            klient = k
            tor = k.torStatus()
            phase = if (k.eingerichtet()) Phase.Gesperrt else Phase.Willkommen
            if (tor?.phase != TorPhase.AUS) bereich.launch { versuch { k.torStarten() } }
        } catch (e: Exception) {
            phase = Phase.Defekt(Fehlertext.von(e))
        }
    }

    fun zu(p: Phase) {
        phase = p
    }

    /** After a successful unlock or registration. */
    suspend fun entsperrt() {
        val k = klient ?: return
        val e = versuch { k.einstellungen() }
        phase = if (e?.einfuehrungOffen == true) Phase.Einfuehrung else Phase.Offen
        val schutz = bildschirmschutz
        bereich.launch {
            if (schutz != null) versuch { k.schutzstatusSetzen(schutz) }
            versuch { k.synchronisieren() }
        }
        pushAnmelden()
    }

    /** What is on screen: who a screenshot concerns (AE-20). */
    val sicht = Sichtbarkeit()

    /** Whether FLAG_SECURE is on (set by the activity at start and on change). */
    var bildschirmschutz: Boolean? = null
        private set

    /** A screenshot was taken (Android 14+ callback): encrypted notice to the affected chats. */
    fun bildschirmfotoGemacht() {
        val k = klient ?: return
        val z = sicht.ziel ?: return
        if (phase != Phase.Offen) return
        bereich.launch { versuch { k.bildschirmfotoMelden(z.gruppen, z.beschreibung) } }
    }

    /** Protection state changed (or became known): every chat gets it (peer warning, AE-20). */
    fun schutzstatusMelden(an: Boolean) {
        if (bildschirmschutz == an) return
        bildschirmschutz = an
        val k = klient ?: return
        if (phase != Phase.Offen && phase != Phase.Einfuehrung) return
        bereich.launch { versuch { k.schutzstatusSetzen(an) } }
    }

    /** Firebase handed over a token: registered right away when unlocked, else after the next unlock. */
    suspend fun pushTokenErhalten(token: String) {
        pushToken = token
        pushFehler = false
        pushAnmelden()
    }

    /**
     * Sends the token to the server (`PUT /api/push`, art „fcm“, ton „standard“: the sound is
     * chosen on the device, BA-30), or removes this device's subscription when notifications are
     * off. Runs in the app's scope: callers are screens that disappear with the phase change of
     * [entsperrt], and their cancelled scope aborted every registration silently (FE-05).
     */
    suspend fun pushAnmelden() = bereich.launch { pushAnmeldenJetzt() }.join()

    private suspend fun pushAnmeldenJetzt() {
        val k = klient ?: return
        if (phase != Phase.Offen && phase != Phase.Einfuehrung) return
        if (!Benachrichtigungen.an) {
            versuch { k.pushAus() }
            return
        }
        val t = pushToken ?: return
        // FE-05: a failed registration was silent, so the device never got pushes and nobody
        // could tell. Shown in the settings and retried when the app comes to the foreground.
        pushAnmeldungFehlt = versuch { k.pushSetzen("fcm", t, "standard") } == null
    }

    /** „Benachrichtigungen“ switched on or off (BA-30): stored on the device, server updated right away. */
    suspend fun benachrichtigungenSetzen(c: android.content.Context, an: Boolean) {
        Benachrichtigungen.anSetzen(c, an)
        pushAnmelden()
    }

    /**
     * A push woke the app (content-free data message): fetch if unlocked. Returns whether to show
     * the notification – true when there is no core, it is locked or the fetch failed (BA-30).
     */
    suspend fun geweckt(): Boolean {
        val k = klient ?: return true
        return versuch { k.geweckt() } ?: true
    }

    suspend fun einfuehrungFertig() {
        klient?.let { k ->
            versuch { k.einstellungenSetzen(k.einstellungen().copy(einfuehrungOffen = false)) }
        }
        phase = Phase.Offen
    }

    suspend fun sperren() {
        klient?.sperren()
        phase = Phase.Gesperrt
    }

    /** App went to the background (auto-lock timer runs in the core). */
    suspend fun hintergrund() {
        versuch { klient?.hintergrund() }
    }

    /** App visible again: lock screen if the auto-lock time passed. */
    suspend fun vordergrund() {
        val k = klient ?: return
        if (phase != Phase.Offen && phase != Phase.Einfuehrung) return
        if (versuch { k.vordergrund() } == true) phase = Phase.Gesperrt
    }

    /** Account gone on this device (deleted, emergency/remote wipe): back to the welcome screen. */
    fun zurueckgesetzt(hinweis: String?) {
        klient?.close()
        klient = null
        this.hinweis = hinweis
        phase = Phase.Start
        starten()
    }

    /**
     * „Passphrase vergessen?“ → delete all data of this device (store, wrappers, device key)
     * while locked; the account stays on the server and on other devices.
     */
    fun lokalLoeschen() {
        klient?.close()
        klient = null
        konfiguration.plattform?.loeschen()
        konfiguration.verzeichnis.deleteRecursively()
        zurueckgesetzt("Die Daten auf diesem Gerät sind gelöscht.")
    }

    // Beobachter events (main thread).
    internal fun meldenGesperrt() {
        val k = klient ?: return
        if (!k.eingerichtet()) {
            zurueckgesetzt("Die Daten dieses Geräts wurden gelöscht.")
        } else if (phase != Phase.Willkommen && phase != Phase.Registrieren && phase != Phase.Koppeln) {
            phase = Phase.Gesperrt
        }
    }

    internal fun meldenKontakte() {
        kontakteStand++
    }

    internal fun meldenChat(gruppe: String) {
        zuletztGeaenderterChat = gruppe
        chatStand++
    }

    internal fun meldenTor(s: TorStatus) {
        if (s.phase == TorPhase.FEHLER && tor?.phase != TorPhase.FEHLER) torProblemGeschlossen = false
        tor = s
    }

    fun torProblemSchliessen() {
        torProblemGeschlossen = true
    }

    /** „Erneut versuchen“: new bootstrap attempt (D-34; never a connection without Tor). */
    suspend fun torErneutVersuchen() {
        val k = klient ?: return
        if (torVersuchLaeuft) return
        torVersuchLaeuft = true
        torProblemGeschlossen = false
        versuch { k.torStarten() }
        tor = k.torStatus()
        torVersuchLaeuft = false
    }

    internal fun aufHauptfaden(arbeit: () -> Unit) {
        bereich.launch(Dispatchers.Main) { arbeit() }
    }
}

/** Core callbacks arrive on Rust threads; hop to the main thread. */
private class Bruecke(modell: AppModell) : Beobachter {
    private val ref = java.lang.ref.WeakReference(modell)

    private fun m(arbeit: AppModell.() -> Unit) {
        val m = ref.get() ?: return
        m.aufHauptfaden { m.arbeit() }
    }

    override fun gesperrt() = m { meldenGesperrt() }
    override fun kontakteGeaendert() = m { meldenKontakte() }
    override fun chatGeaendert(gruppe: String) = m { meldenChat(gruppe) }
    override fun torGeaendert(status: TorStatus) = m { meldenTor(status) }
    // Typing indicator (BA-33): refresh the chat for now; BA-34 shows `tipptGerade`.
    override fun tippenGeaendert(gruppe: String) = m { meldenChat(gruppe) }
}

/**
 * The app's data directory (store, Tor state, wrappers) lives in `noBackupFilesDir`: Android
 * never puts it into cloud or device-transfer backups (also `allowBackup=false` and the data
 * extraction rules). Moving to a new phone works only by pairing.
 */
object Speicherort {
    fun vorbereiten(verzeichnis: File) {
        if (!verzeichnis.isDirectory && !verzeichnis.mkdirs()) error("Speicherort nicht anlegbar")
    }

    const val BACKUP_TEXT = "Chats und Schlüssel sind von Google- und Geräte-Backups ausgenommen. Ein aus einem Backup wiederhergestelltes Telefon startet ohne Chats. Auf ein neues Gerät kommst du nur, indem du es unter „Einstellungen → Meine Geräte“ mit einem deiner Geräte koppelst."
}
