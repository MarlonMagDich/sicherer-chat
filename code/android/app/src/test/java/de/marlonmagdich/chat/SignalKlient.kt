package de.marlonmagdich.chat

import uniffi.klient.Weg
import uniffi.klient.Systemart
import uniffi.klient.Mitgliedsstand
import uniffi.klient.MitgliedAnsicht
import uniffi.klient.Kontaktzustand
import uniffi.klient.KontaktAnsicht
import uniffi.klient.GruppeAnsicht
import uniffi.klient.Geraetestufe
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
    override suspend fun chatRegel(gruppe: String) = Regel(86_400uL, 604_800uL)
    override suspend fun sendenImHintergrund(gruppe: String, text: String, einmal: Boolean): NachrichtAnsicht {
        freigabe.receive()
        check(!sendeFehler)
        return nachricht("kern-${gespeichert.size}", text, Sendestatus.SENDET).also { gespeichert = gespeichert + it }
    }
    override suspend fun abholen(gruppe: String) = Unit
    override suspend fun ansehen(gruppe: String) = Unit
    override suspend fun tippen(gruppe: String, tippt: Boolean) = Unit
    override suspend fun kontakte() = emptyList<KontaktAnsicht>()
    /** Who types in every chat. */
    var tippende: List<String> = emptyList()
    override fun tipptGerade(gruppe: String) = tippende
    var mitglieder: List<MitgliedAnsicht> = emptyList()
    var admin = false
    override suspend fun gruppe(gruppe: String) = GruppeAnsicht(gruppe, "Runde", admin, mitglieder, false, 0uL)
    override suspend fun mitgliedGeraetestufe(name: String, identitaet: String): Geraetestufe = throw IllegalStateException()
    /** Requests and acceptances; each waits for [kontaktsperre] and fails with [kontaktFehler]. */
    val kontaktAufrufe = mutableListOf<String>()
    var kontaktsperre: CompletableDeferred<Unit>? = null
    var kontaktFehler: Exception? = null
    private suspend fun kontaktlauf(aufruf: String, identitaet: String, stand: Mitgliedsstand): KontaktAnsicht {
        kontaktAufrufe += aufruf
        kontaktsperre?.await()
        kontaktFehler?.let { throw it }
        mitglieder = mitglieder.map { if (it.identitaet == identitaet) it.copy(stand = stand) else it }
        return KontaktAnsicht(identitaet, "chat-$identitaet", Kontaktzustand.UNVERIFIZIERT, Weg.NAME, 0uL, false, 1u, false)
    }
    override suspend fun mitgliedAnfragen(gruppe: String, identitaet: String) =
        kontaktlauf("anfragen $gruppe $identitaet", identitaet, Mitgliedsstand.Angefragt("chat-$identitaet"))
    override suspend fun anfrageAnnehmen(gruppe: String) =
        kontaktlauf("annehmen $gruppe", gruppe.removePrefix("anfrage-"), Mitgliedsstand.Kontakt("chat-${gruppe.removePrefix("anfrage-")}"))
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

        /** Foreign message in a group. */
        fun von(absender: String, id: String, text: String) =
            nachricht(id, text, null).copy(absender = absender, absenderIdentitaet = absender, absenderMarke = "Gruppenmitglied")

        fun systemzeile(id: String, text: String, art: Systemart) = nachricht(id, text, null).copy(system = true, systemart = art)

        fun mitglied(name: String, stand: Mitgliedsstand, admin: Boolean = false) = MitgliedAnsicht(
            name = name, identitaet = name, admin = admin, eigen = stand is Mitgliedsstand.Selbst, marke = "Gruppenmitglied",
            zustand = Kontaktzustand.UNVERIFIZIERT, warnung = null, stand = stand, geraete = 1u,
        )

        /** One member per state, named after it. */
        val alleStaende = listOf(
            mitglied("ich", Mitgliedsstand.Selbst, admin = true),
            mitglied("neu", Mitgliedsstand.Keiner),
            mitglied("offen", Mitgliedsstand.Angefragt("chat-offen")),
            mitglied("fragt", Mitgliedsstand.FragtAn("anfrage-fragt")),
            mitglied("kontakt", Mitgliedsstand.Kontakt("chat-kontakt")),
            mitglied("blockiert", Mitgliedsstand.Blockiert),
            mitglied("doppelt", Mitgliedsstand.Namensgleich),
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
