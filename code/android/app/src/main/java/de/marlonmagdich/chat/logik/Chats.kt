package de.marlonmagdich.chat.logik

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CancellationException
import uniffi.klient.Chatart
import uniffi.klient.Chatzeile
import uniffi.klient.EinmalInhalt
import uniffi.klient.Geraetestufe
import uniffi.klient.GruppeAnsicht
import uniffi.klient.Klient
import uniffi.klient.KontaktAnsicht
import uniffi.klient.Kontaktzustand
import uniffi.klient.NachrichtAnsicht
import uniffi.klient.NeueDatei
import uniffi.klient.Regel
import uniffi.klient.regelText

/** Chat list. */
class Chatliste(private val klient: Klient) {
    var chats: List<Chatzeile> by mutableStateOf(emptyList())
        private set
    /** Muted chats/groups (BA-30): a small icon in the row. */
    var stumm: Set<String> by mutableStateOf(emptySet())
        private set
    var geladen by mutableStateOf(false)
        private set
    var fehler: String? by mutableStateOf(null)
        private set
    /** First load or reload running: screens show the loading capsule (D-34, AE-18). */
    var istLaden by mutableStateOf(false)
        private set

    suspend fun laden() {
        istLaden = true
        try {
            chats = klient.chats().sortedByDescending { it.aktivitaetMs }
            stumm = versuch { klient.stummeChats().toSet() } ?: stumm
            fehler = null
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            fehler = Fehlertext.von(e)
        } finally {
            istLaden = false
            geladen = true
        }
    }

    suspend fun aktualisieren() {
        versuch { klient.synchronisieren() }
        laden()
    }
}

/**
 * One chat: messages, sending text/files (optionally one-time), self-destruct rule, key-change
 * banner, one-time view.
 */
class ChatModell(private val klient: Klient, val gruppe: String) {
    var zeile: Chatzeile? by mutableStateOf(null)
        private set
    var nachrichten: List<NachrichtAnsicht> by mutableStateOf(emptyList())
        private set
    var regel: Regel? by mutableStateOf(null)
        private set
    var standardRegel: Regel? by mutableStateOf(null)
        private set
    var kontakt: KontaktAnsicht? by mutableStateOf(null)
        private set
    var gruppeInfo: GruppeAnsicht? by mutableStateOf(null)
        private set
    var entwurf by mutableStateOf("")
    /** Next message as one-time message (T07). */
    var einmal by mutableStateOf(false)
    var sendet by mutableStateOf(false)
        private set
    var fehler: String? by mutableStateOf(null)
    /** Opened one-time content (shown full screen until closed). */
    var offen: Pair<String, EinmalInhalt>? by mutableStateOf(null)
        private set
    var istLaden by mutableStateOf(false)
        private set

    val istGruppe: Boolean get() = zeile?.art == Chatart.GRUPPE
    val titel: String get() = zeile?.titel ?: kontakt?.name ?: gruppeInfo?.name ?: ""
    val schluesselGeaendert: Boolean get() = kontakt?.zustand == Kontaktzustand.SCHLUESSEL_GEAENDERT

    /** 1:1: device level of the contact (loaded once per chat screen). */
    var geraetestufe: Geraetestufe? by mutableStateOf(null)
        private set

    /** Banner at the chat top (AE-20): unsafe contact device, missing screenshot protection. */
    val warnungen: List<Chatwarnung>
        get() = Chatwarnungen.liste(istGruppe, titel, geraetestufe, zeile?.ohneBildschirmschutz.orEmpty())
    val beendet: Boolean get() = zeile?.beendet ?: false
    val gestoert: Boolean get() = (zeile?.gestoert ?: false) && !beendet
    val pausiert: Boolean get() = (zeile?.pausiert ?: false) || schluesselGeaendert || gestoert
    val verlaesst: Boolean get() = gruppeInfo?.verlassen ?: false

    val platzhalter: String
        get() = when {
            gestoert -> "Chat gestört"
            verlaesst -> "Du verlässt die Gruppe"
            pausiert -> "Chat pausiert"
            else -> "Nachricht schreiben"
        }

    val sendenMoeglich: Boolean
        get() = !sendet && !pausiert && !beendet && entwurf.isNotBlank() && entwurf.length <= Texte.MAX_TEXT

    val regelKnopf: String
        get() {
            val r = regel ?: standardRegel ?: return "Selbstlöschung"
            return "Selbstlöschung: ${regelText(r)}" + if (regel == null) " (Standard)" else ""
        }

    suspend fun laden() {
        istLaden = true
        try {
            zeile = klient.chats().firstOrNull { it.gruppe == gruppe }
            nachrichten = klient.nachrichten(gruppe)
            regel = klient.chatRegel(gruppe)
            standardRegel = versuch { klient.einstellungen().selbstloeschen }
            if (zeile?.art == Chatart.GRUPPE) {
                gruppeInfo = versuch { klient.gruppe(gruppe) }
            } else {
                kontakt = versuch { klient.kontakte().firstOrNull { it.gruppe == gruppe } }
                val k = kontakt
                if (geraetestufe == null && k != null) geraetestufe = versuch { klient.kontaktGeraetestufe(k.name) }
            }
            versuch { klient.ansehen(gruppe) }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            fehler = Fehlertext.von(e)
        } finally {
            istLaden = false
        }
    }

    /** Fetch new messages from the server, then reload. */
    suspend fun abholen() {
        istLaden = true
        versuch { klient.abholen(gruppe) }
        laden()
    }

    suspend fun senden() {
        if (!sendenMoeglich) return
        val text = entwurf.trim()
        val alsEinmal = einmal
        sendet = true
        fehler = null
        entwurf = ""
        try {
            klient.senden(gruppe, text, alsEinmal)
            einmal = false
            laden()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            entwurf = text
            fehler = Fehlertext.von(e, "Die Nachricht konnte nicht gesendet werden.")
        } finally {
            sendet = false
        }
    }

    /** Image or file, with the draft as caption. */
    suspend fun dateiSenden(name: String, typ: String, inhalt: ByteArray, vorschau: String?) {
        Texte.dateiPruefen(inhalt.size.toLong())?.let {
            fehler = it
            return
        }
        val text = entwurf.trim()
        val alsEinmal = einmal
        sendet = true
        fehler = null
        try {
            klient.dateiSenden(gruppe, NeueDatei(name, typ, inhalt, vorschau), text, alsEinmal)
            entwurf = ""
            einmal = false
            laden()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            fehler = Fehlertext.von(e, "Die Datei konnte nicht gesendet werden.")
        } finally {
            sendet = false
        }
    }

    /** Attachments waiting in the preview (R-35); null = no preview open. */
    var auswahl: Anhangauswahl? by mutableStateOf(null)

    /** Opens the preview with [neu] (or adds to an open one); einmal starts as in the composer. */
    fun vorschauOeffnen(neu: List<Auswahlanhang>) {
        if (neu.isEmpty()) return
        auswahl = auswahl?.mit(neu) ?: Anhangauswahl(neu, einmal)
    }

    fun auswahlVerwerfen() {
        auswahl = null
    }

    /**
     * Sends the preview's attachments in one go (caption = draft, einmal from the preview).
     * Returns true when sent; on refusal the preview stays open with the reason in [fehler].
     */
    suspend fun auswahlSenden(): Boolean {
        val a = auswahl ?: return false
        if (a.anhaenge.isEmpty()) return false
        a.problem?.let {
            fehler = it
            return false
        }
        val text = entwurf.trim()
        sendet = true
        fehler = null
        return try {
            klient.dateienSenden(gruppe, a.anhaenge.map { NeueDatei(it.name, it.typ, it.inhalt, it.vorschau) }, text, a.einmal)
            auswahl = null
            entwurf = ""
            einmal = false
            laden()
            true
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            fehler = Fehlertext.von(e, "Die Anhänge konnten nicht gesendet werden.")
            false
        } finally {
            sendet = false
        }
    }

    /** Sends a recorded voice message (AAC in MP4, R-36) with the composer's einmal state. */
    suspend fun spracheSenden(daten: ByteArray, sekunden: Int): Boolean {
        val alsEinmal = einmal
        sendet = true
        fehler = null
        return try {
            klient.sprachnachrichtSenden(gruppe, daten, "audio/mp4", sekunden.coerceIn(1, Texte.MAX_SPRACHE).toUInt(), alsEinmal)
            einmal = false
            laden()
            true
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            fehler = Fehlertext.von(e, "Die Sprachnachricht konnte nicht gesendet werden.")
            false
        } finally {
            sendet = false
        }
    }

    suspend fun dateiLaden(n: NachrichtAnsicht): ByteArray = klient.dateiLaden(gruppe, n.id)

    suspend fun regelSetzen(r: Regel?): Boolean = try {
        klient.chatRegelSetzen(gruppe, r)
        regel = klient.chatRegel(gruppe)
        true
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        fehler = Fehlertext.von(e)
        false
    }

    suspend fun schluesselBestaetigen() {
        try {
            kontakt = klient.schluesselwechselBestaetigen(gruppe)
            laden()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            fehler = Fehlertext.von(e)
        }
    }

    // One-time view (T07).

    suspend fun einmalOeffnen(n: NachrichtAnsicht) {
        if (!einmalOeffenbar(n)) return
        try {
            offen = n.id to klient.einmalOeffnen(gruppe, n.id)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            fehler = Fehlertext.von(e)
        }
    }

    /** Closing deletes the content for good. */
    suspend fun einmalSchliessen() {
        val o = offen ?: return
        offen = null
        versuch { klient.einmalSchliessen(gruppe, o.first) }
        laden()
    }

    /** Deletes an own message for everyone (AE-20, encrypted control message). */
    suspend fun fuerAlleLoeschen(n: NachrichtAnsicht): Boolean {
        if (!n.eigen) return false
        return try {
            klient.fuerAlleLoeschen(gruppe, n.id)
            laden()
            true
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            fehler = Fehlertext.von(e, "Die Nachricht konnte nicht gelöscht werden.")
            false
        }
    }

    companion object {
        /** Placeholder text of a one-time message bubble. */
        fun einmalText(n: NachrichtAnsicht): String {
            if (n.eigen) {
                if (n.geoeffnetVon.isEmpty()) {
                    return if (n.geoeffnet) "Einmal-Nachricht – geöffnet" else "Einmal-Nachricht – noch nicht geöffnet"
                }
                return "Einmal-Nachricht – geöffnet von ${n.geoeffnetVon.joinToString(", ")}"
            }
            return if (n.geoeffnet) "Einmal-Nachricht – geöffnet" else "Einmal-Nachricht – antippen zum Öffnen"
        }

        fun einmalOeffenbar(n: NachrichtAnsicht): Boolean = n.einmal && !n.eigen && !n.geoeffnet
    }
}
