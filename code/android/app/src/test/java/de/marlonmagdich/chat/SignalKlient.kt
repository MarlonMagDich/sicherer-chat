package de.marlonmagdich.chat

import de.marlonmagdich.chat.logik.AppModell
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.sync.withLock
import uniffi.klient.Chatart
import uniffi.klient.Chatzeile
import uniffi.klient.Einstellungen
import uniffi.klient.Entsperrart
import uniffi.klient.Entsperrweg
import uniffi.klient.FehlversucheAnsicht
import uniffi.klient.Klient
import uniffi.klient.NachrichtAnsicht
import uniffi.klient.NoHandle
import uniffi.klient.Quittungseinstellung
import uniffi.klient.Regel
import uniffi.klient.Sendestatus

/** Core stand-in for the chat signals (BA-34/T09): answers only what these tests need. */
class SignalKlient : Klient(NoHandle) {
    var wege: List<Entsperrweg> = emptyList()
    var gespeichert: List<NachrichtAnsicht> = emptyList()
    var sendeFehler = false
    /** One entry lets one held-back send finish. */
    val freigabe = Channel<Unit>(Channel.UNLIMITED)
    val erneut = mutableListOf<String>()
    var scans = 0
    val scan = CompletableDeferred<Unit>()
    var global = true
    var wahl: Boolean? = null
    var partnerAus = false

    override fun eingerichtet() = true
    override fun entsperrwege() = wege
    override fun fehlversuche() = FehlversucheAnsicht(0u, 0uL, null, "")
    override suspend fun entsperrenMitGeraet() {
        scans++
        scan.await()
    }
    override suspend fun einstellungen(): Einstellungen = throw IllegalStateException()
    /** Set: [hintergrund] waits for it; both outbox calls answer [ausgangsende]. */
    var ausgangsperre: CompletableDeferred<Unit>? = null
    var ausgangsende = uniffi.klient.Ausgangsende.FERTIG
    var nachgeholt = 0
    override suspend fun hintergrund(hoechstensS: UInt): uniffi.klient.Ausgangsende {
        ausgangsperre?.await()
        return ausgangsende
    }
    override suspend fun ausgangNachholen(hoechstensS: UInt): uniffi.klient.Ausgangsende {
        nachgeholt++
        return ausgangsende
    }
    var abrufe = 0
    /** Set: [synchronisieren] waits for it. */
    var abrufsperre: kotlinx.coroutines.CompletableDeferred<Unit>? = null
    /** The next fetch fails (offline). */
    var abrufFehler = false
    /** Stored chats; [neueChats] replace them when a fetch is done. */
    var chatzeilen: List<Chatzeile> = emptyList()
    var neueChats: List<Chatzeile>? = null
    var stummgeschaltet: List<String> = emptyList()
    /** Like the core's state lock: held for the whole fetch, every read waits for it. */
    private val zustand = kotlinx.coroutines.sync.Mutex()
    override suspend fun synchronisieren() = zustand.withLock {
        abrufe++
        abrufsperre?.await()
        check(!abrufFehler)
        neueChats?.let { chatzeilen = it }
        Unit
    }
    /** Set: [chats] waits for it. */
    var listensperre: CompletableDeferred<Unit>? = null
    override suspend fun chats(): List<Chatzeile> = zustand.withLock { listensperre?.await(); chatzeilen }
    override suspend fun stummeChats(): List<String> = zustand.withLock { stummgeschaltet }
    override suspend fun nachrichten(gruppe: String) = gespeichert
    override suspend fun chatRegel(gruppe: String): Regel = throw IllegalStateException()
    override suspend fun sendenImHintergrund(gruppe: String, text: String, einmal: Boolean): NachrichtAnsicht {
        freigabe.receive()
        check(!sendeFehler)
        return nachricht("kern-${gespeichert.size}", text, Sendestatus.SENDET).also { gespeichert = gespeichert + it }
    }
    override suspend fun erneutSenden(gruppe: String, nachricht: String) {
        erneut += nachricht
    }
    var quittungenKaputt = false
    val neuGeladen = mutableListOf<String>()
    override suspend fun chatNeuLaden(gruppe: String) {
        neuGeladen += gruppe
    }
    override suspend fun benutzername() = "anna"
    override fun notfallEingerichtet() = false
    override suspend fun blockierte() = emptyList<uniffi.klient.BlockiertAnsicht>()
    var lesungen = 0
    /** Holds reads back; they answer with the value from their start. */
    var lesesperre: CompletableDeferred<Unit>? = null
    override suspend fun quittungen(): Boolean {
        val wert = global
        lesungen++
        lesesperre?.await()
        return if (quittungenKaputt) throw IllegalStateException() else wert
    }
    override suspend fun quittungenSetzen(an: Boolean) {
        global = an
    }
    var chatLesungen = 0

    /** Holds the next read (only one) or the writes of one chat back; a read answers with the value from its start. */
    var chatLesesperre: CompletableDeferred<Unit>? = null
    var schreibsperre: CompletableDeferred<Unit>? = null
    var schreibFehler = false
    override suspend fun chatQuittungen(gruppe: String): Quittungseinstellung {
        val wert = Quittungseinstellung(wahl ?: global, wahl, partnerAus)
        chatLesungen++
        chatLesesperre.also { chatLesesperre = null }?.await()
        return wert
    }
    override suspend fun chatQuittungenSetzen(gruppe: String, an: Boolean?) {
        schreibsperre?.await()
        check(!schreibFehler)
        wahl = an
    }

    companion object {
        fun nachricht(id: String, text: String, status: Sendestatus?) = NachrichtAnsicht(
            id = id, eigen = status != null, text = text, zeitMs = 1_766_400_000_000uL, zustand = null, sendestatus = status,
            absender = null, absenderIdentitaet = null, absenderMarke = "", absenderWarnung = null, datei = null, einmal = false,
            geoeffnet = false, geoeffnetVon = emptyList(), unbekannt = false, loeschtInMs = 0uL, system = false, systemart = null,
        )

        fun chat(titel: String, text: String?, zeit: ULong = 1uL, ungelesen: UInt = 0u, art: Chatart = Chatart.KONTAKT) = Chatzeile(
            gruppe = titel, titel = titel, art = art, letzte = text?.let { nachricht("n", it, null) }, ungelesen = ungelesen,
            aktivitaetMs = zeit, pausiert = false, beendet = false, gestoert = false, ohneBildschirmschutz = emptyList(),
        )

        /** Sets a value of the app model that only the model itself may change. */
        fun setzen(a: AppModell, name: String, art: Class<*>, wert: Any) {
            AppModell::class.java.getDeclaredMethod(name, art).apply { isAccessible = true }.invoke(a, wert)
        }

        fun geraeteweg() = Entsperrweg("1", Entsperrart.PLATTFORM, "")
    }
}
