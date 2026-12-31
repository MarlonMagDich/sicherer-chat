package de.marlonmagdich.chat.logik

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.SnapshotStateList
import kotlinx.coroutines.CancellationException
import uniffi.klient.BlockiertAnsicht
import uniffi.klient.Einladung
import uniffi.klient.Einladungen
import uniffi.klient.Einstellungen
import uniffi.klient.FehlversucheAnsicht
import uniffi.klient.GeraetAnsicht
import uniffi.klient.Klient
import uniffi.klient.Meldegrund
import uniffi.klient.NachrichtAnsicht
import uniffi.klient.Regel

/**
 * Settings: invites, emergency passphrase, failed-attempt wipe, self-destruct defaults,
 * passphrase, blocked accounts, account deletion.
 */
class SicherheitsEinstellungen(val klient: Klient) {
    var name by mutableStateOf("")
        private set
    var einstellungen: Einstellungen? by mutableStateOf(null)
        private set
    var einladungen: Einladungen? by mutableStateOf(null)
        private set
    var neueEinladung: Einladung? by mutableStateOf(null)
        private set
    var notfall by mutableStateOf(false)
        private set
    var versuche: FehlversucheAnsicht? by mutableStateOf(null)
        private set
    var blockierte: List<BlockiertAnsicht> by mutableStateOf(emptyList())
        private set
    var laeuft by mutableStateOf(false)
        private set
    var fehler: String? by mutableStateOf(null)
        private set
    var meldung: String? by mutableStateOf(null)
        private set
    /** Values are there; before that the screens show skeleton tiles (AE-23). */
    var geladen by mutableStateOf(false)
        private set
    var einladungenGeladen by mutableStateOf(false)
        private set
    /** Global switch „Lesebestätigungen“ (AE-23); `null` until its value was read. */
    var quittungen: Boolean? by mutableStateOf(null)
        private set
    /** Why the switch is unavailable. */
    var quittungenFehler: String? by mutableStateOf(null)
        private set
    /** A read is in flight; retry waits for it. */
    var quittungenLaedt by mutableStateOf(false)
        private set
    private var quittungenSchreibt = false
    /** Counts finished writes: a read that began before one is outdated. */
    private var quittungenStand = 0

    /** Shows the new state at once; a failure reverts it. */
    suspend fun quittungenSetzen(an: Boolean) {
        val vorher = quittungen ?: return
        if (laeuft || an == vorher) return
        quittungen = an
        quittungenSchreibt = true
        val gespeichert = ausfuehren {
            try {
                klient.quittungenSetzen(an)
            } finally {
                quittungenSchreibt = false
                quittungenStand++
            }
        }
        if (!gespeichert) quittungen = vorher
    }

    /** A failed read never guesses a value; one already read stays. One read at a time, and none overwrites a newer write. */
    suspend fun quittungenLaden() {
        if (quittungenLaedt) return
        quittungenLaedt = true
        val stand = quittungenStand
        try {
            val f = fehlerVon("Die Einstellung konnte nicht geladen werden.") {
                val wert = klient.quittungen()
                if (!quittungenSchreibt && stand == quittungenStand) quittungen = wert
            }
            quittungenFehler = if (quittungen == null) f else null
        } finally {
            quittungenLaedt = false
        }
    }

    suspend fun laden() {
        name = versuch { klient.benutzername() } ?: ""
        einstellungen = versuch { klient.einstellungen() }
        notfall = versuch { klient.notfallEingerichtet() } ?: false
        versuche = klient.fehlversuche()
        quittungenLaden()
        blockierte = versuch { klient.blockierte() } ?: emptyList()
        geladen = true
    }

    suspend fun einladungenLaden() {
        fehlerVon("Die offenen Einladungen konnten nicht geladen werden.") { einladungen = klient.einladungen() }?.let { fehler = it }
        einladungenGeladen = true
    }

    fun einladungLink(code: String) = uniffi.klient.einladungslinkBauen(uniffi.klient.Einladungsart.KONTO, code)

    /** Runs one settings action; true on success. */
    suspend fun ausfuehren(erfolg: String? = null, sonst: String = Fehlertext.STANDARD, arbeit: suspend () -> Unit): Boolean {
        if (laeuft) return false
        laeuft = true
        fehler = null
        meldung = null
        try {
            arbeit()
            meldung = erfolg
            laden()
            return true
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            fehler = Fehlertext.von(e, sonst)
            return false
        } finally {
            laeuft = false
        }
    }

    suspend fun einladungErstellen() {
        ausfuehren(sonst = "Die Einladung konnte nicht erstellt werden.") { neueEinladung = klient.einladungErstellen() }
        einladungenLaden()
    }

    suspend fun einladungZurueckziehen(e: Einladung) {
        ausfuehren(sonst = "Die Einladung konnte nicht zurückgezogen werden.") { klient.einladungZurueckziehen(e.id) }
        if (neueEinladung?.id == e.id) neueEinladung = null
        einladungenLaden()
    }

    suspend fun loeschenNachSetzen(n: UInt?) {
        ausfuehren { klient.fehlversucheLoeschenSetzen(n) }
    }

    suspend fun selbstloeschenSetzen(r: Regel): Boolean {
        val e = einstellungen?.copy(selbstloeschen = r) ?: return false
        return ausfuehren { klient.einstellungenSetzen(e) }
    }

    /** Generated new passphrase with recall check (AE-19). */
    var neuePassphrase by mutableStateOf(PassphraseWahl())
        private set

    /** Generated new emergency passphrase with recall check (AE-19). */
    var neueNotfall by mutableStateOf(PassphraseWahl())
        private set

    /** Wrong answers: show the words again; false when not passed. */
    private fun abfrageBestanden(w: PassphraseWahl): Boolean {
        if (w.bestanden) return true
        meldung = null
        fehler = PassphraseWahl.FALSCH
        w.zurueck()
        return false
    }

    /** Recall check passed → change to the generated passphrase. */
    suspend fun passphraseAendern(alt: String): Boolean {
        val w = neuePassphrase
        if (!w.abfrageVollstaendig || laeuft || !abfrageBestanden(w)) return false
        val neu = w.vorschlag.text
        val ok = ausfuehren("Passphrase geändert.", "Die Passphrase konnte nicht geändert werden.") { klient.passphraseAendern(alt, neu) }
        if (ok) neuePassphrase = PassphraseWahl()
        return ok
    }

    /** As [passphraseAendern] for the emergency passphrase (the core rejects the main passphrase). */
    suspend fun notfallSetzen(passphrase: String): Boolean {
        val w = neueNotfall
        if (!w.abfrageVollstaendig || laeuft || !abfrageBestanden(w)) return false
        val notfall = w.vorschlag.text
        val ok = ausfuehren("Die Notfall-Passphrase ist eingerichtet.") { klient.notfallSetzen(passphrase, notfall) }
        if (ok) neueNotfall = PassphraseWahl()
        return ok
    }

    suspend fun notfallEntfernen() {
        ausfuehren("Die Notfall-Passphrase ist entfernt.") { klient.notfallEntfernen() }
    }

    suspend fun blockierungAufheben(b: BlockiertAnsicht) {
        ausfuehren("${b.name} ist freigegeben.") { klient.blockierungAufheben(b.identitaet) }
    }

    suspend fun kontoLoeschen(): Boolean = ausfuehren(sonst = "Das Konto konnte nicht gelöscht werden.") { klient.kontoLoeschen() }

    companion object {
        val LOESCHEN_NACH: List<Pair<UInt?, String>> = listOf(
            null to "Aus", 5u to "Nach 5 Fehlversuchen", 10u to "Nach 10 Fehlversuchen", 20u to "Nach 20 Fehlversuchen",
        )
    }
}

/** Own devices: list, rename, remove (with remote wipe), add. */
class GeraeteModell(private val klient: Klient) {
    sealed interface Koppeln {
        data object Aus : Koppeln
        data object Scannen : Koppeln
        data object Laeuft : Koppeln
        data class Fertig(val text: String) : Koppeln
    }

    var geraete: List<GeraetAnsicht> by mutableStateOf(emptyList())
        private set
    var geladen by mutableStateOf(false)
        private set
    var koppeln: Koppeln by mutableStateOf(Koppeln.Aus)
        private set
    var laeuft by mutableStateOf(false)
        private set
    var fehler: String? by mutableStateOf(null)
        private set
    var meldung: String? by mutableStateOf(null)
        private set

    suspend fun laden() {
        fehlerVon { geraete = klient.geraete() }?.let { fehler = it }
        geladen = true
    }

    suspend fun umbenennen(g: GeraetAnsicht, name: String) {
        ausfuehren(null) { klient.geraetUmbenennen(g.geraet, name.take(40)) }
    }

    /** Removes another device; it loses access at once and wipes itself at its next connection. */
    suspend fun entfernen(g: GeraetAnsicht) {
        val n = g.name.ifEmpty { "Das Gerät" }
        ausfuehren("$n ist entfernt und kann keine neuen Nachrichten mehr lesen. Beim nächsten Verbinden löscht es alle Chat-Daten.") {
            klient.geraetEntfernen(g.id)
        }
    }

    fun scannenStarten() {
        fehler = null
        meldung = null
        koppeln = Koppeln.Scannen
    }

    fun abbrechen() {
        koppeln = Koppeln.Aus
    }

    /** Scanned pairing QR of the new device. Returns true to stop the camera. */
    suspend fun gescannt(text: String): Boolean {
        if (koppeln != Koppeln.Scannen) return true
        koppeln = Koppeln.Laeuft
        try {
            val neu = klient.geraetKoppeln(text)
            koppeln = Koppeln.Fertig("Das neue Gerät ist verbunden und in allen Chats.")
            meldung = if (neu.name.isEmpty()) null else "${neu.name} ist verbunden."
            laden()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            fehler = Fehlertext.von(e)
            koppeln = Koppeln.Scannen
        }
        return true
    }

    private suspend fun ausfuehren(erfolg: String?, arbeit: suspend () -> Unit) {
        if (laeuft) return
        laeuft = true
        fehler = null
        meldung = null
        val f = fehlerVon { arbeit() }
        if (f == null) meldung = erfolg else fehler = f
        laeuft = false
        laden()
    }

    companion object {
        fun name(g: GeraetAnsicht) = g.name.ifEmpty { "Unbenanntes Gerät" }
    }
}

/** Report received messages of a chat. */
class MeldenModell(private val klient: Klient, val gruppe: String) {
    var titel by mutableStateOf("")
        private set
    var istKontakt by mutableStateOf(false)
        private set
    var empfangen: List<NachrichtAnsicht> by mutableStateOf(emptyList())
        private set
    var geladen by mutableStateOf(false)
        private set
    val gewaehlt: SnapshotStateList<String> = mutableStateListOf()
    var grund by mutableStateOf(Meldegrund.SPAM)
    var kommentar by mutableStateOf("")
    var auchBlockieren by mutableStateOf(true)
    var laeuft by mutableStateOf(false)
        private set
    var fehler: String? by mutableStateOf(null)
        private set

    val zaehler: String get() = "${gewaehlt.size} von höchstens 20 ausgewählt"

    suspend fun laden() {
        val k = versuch { klient.kontakte().firstOrNull { it.gruppe == gruppe } }
        istKontakt = k != null
        titel = k?.name ?: versuch { klient.gruppe(gruppe) }?.name ?: ""
        val alle = versuch { klient.nachrichten(gruppe) } ?: emptyList()
        empfangen = alle.filter { !it.eigen && !it.einmal }.reversed().take(50)
        geladen = true
    }

    fun umschalten(id: String) {
        fehler = null
        when {
            id in gewaehlt -> gewaehlt.remove(id)
            gewaehlt.size >= 20 -> fehler = "Du kannst höchstens 20 Nachrichten melden."
            else -> gewaehlt.add(id)
        }
    }

    /** Returns the thank-you text on success. */
    suspend fun senden(): String? {
        if (gewaehlt.isEmpty()) {
            fehler = "Wähle mindestens eine Nachricht aus."
            return null
        }
        laeuft = true
        fehler = null
        try {
            klient.nachrichtenMelden(gruppe, gewaehlt.toList(), grund, kommentar.take(1000))
            if (istKontakt && auchBlockieren) {
                klient.kontaktBlockieren(gruppe)
                return "Danke für deine Meldung. $titel ist blockiert."
            }
            return "Danke für deine Meldung."
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            fehler = Fehlertext.von(e, "Die Meldung konnte nicht gesendet werden. Bitte versuche es noch einmal.")
            return null
        } finally {
            laeuft = false
        }
    }
}
