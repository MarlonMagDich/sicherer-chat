package de.marlonmagdich.chat.logik

import kotlinx.coroutines.withContext
import kotlinx.coroutines.NonCancellable
import uniffi.klient.Mitgliedsstand
import uniffi.klient.MitgliedAnsicht
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.runtime.mutableStateListOf
import kotlinx.coroutines.CancellationException
import uniffi.klient.AnfrageAnsicht
import uniffi.klient.Geraetestufe
import uniffi.klient.GruppeAnsicht
import uniffi.klient.Klient
import uniffi.klient.Einladungsart
import uniffi.klient.KontaktAnsicht
import uniffi.klient.einladungslinkBauen
import uniffi.klient.einladungslinkLesen
import uniffi.klient.Kontaktzustand
import uniffi.klient.QrPruefung
import uniffi.klient.SicherheitsnummerAnsicht

/** Runs [arbeit]; rethrows cancellation, else returns the German error text or null on success. */
suspend fun fehlerVon(sonst: String = Fehlertext.STANDARD, arbeit: suspend () -> Unit): String? = try {
    arbeit()
    null
} catch (e: CancellationException) {
    throw e
} catch (e: Exception) {
    Fehlertext.von(e, sonst)
}

/** Contacts hub: list, search, requests, detail actions. */
class KontakteModell(val klient: Klient) {
    var kontakte: List<KontaktAnsicht> by mutableStateOf(emptyList())
        private set
    var anfragen: List<AnfrageAnsicht> by mutableStateOf(emptyList())
        private set
    var geladen by mutableStateOf(false)
        private set
    var suche by mutableStateOf("")
    var treffer: List<KontaktAnsicht>? by mutableStateOf(null)
        private set
    var fehler: String? by mutableStateOf(null)
        private set
    val stufen = mutableStateMapOf<String, Geraetestufe>()

    val sichtbar: List<KontaktAnsicht> get() = treffer ?: kontakte

    val anfragenText: String?
        get() = when (anfragen.size) {
            0 -> null
            1 -> "1 neue Kontaktanfrage"
            else -> "${anfragen.size} neue Kontaktanfragen"
        }

    suspend fun laden() {
        try {
            versuch { klient.eingangAbholen() }
            kontakte = klient.schluesselPruefen().sortedBy { it.name }
            anfragen = klient.anfragen()
            fehler = null
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            fehler = Fehlertext.von(e)
        } finally {
            geladen = true
        }
        suchen()
    }

    /** Call after [suche] changed. */
    suspend fun suchen() {
        val t = suche.trim()
        treffer = if (t.isEmpty()) null else versuch { klient.kontakteSuchen(t) }
    }

    /** Device level of a contact (T08), cached per name. */
    suspend fun stufe(name: String): Geraetestufe? {
        stufen[name]?.let { return it }
        val s = versuch { klient.kontaktGeraetestufe(name) } ?: return null
        stufen[name] = s
        return s
    }

    fun kontakt(gruppe: String): KontaktAnsicht? = kontakte.firstOrNull { it.gruppe == gruppe }

    /** Runs a contact action; null on success, else the German error. */
    suspend fun aktion(sonst: String = "Das hat nicht geklappt.", arbeit: suspend (Klient) -> Unit): String? {
        val f = fehlerVon(sonst) { arbeit(klient) }
        if (f == null) laden()
        return f
    }
}

/** Adding contacts: in person (QR), by name, by code; incoming requests. */
class KontaktHinzufuegen(private val klient: Klient) {
    var eigenerQr: String? by mutableStateOf(null)
        private set
    var qrGueltigBisMs: Long? by mutableStateOf(null)
        private set
    var code: String? by mutableStateOf(null)
        private set
    var codeGueltigBisMs: Long? by mutableStateOf(null)
        private set
    var laeuft by mutableStateOf(false)
        private set
    var meldung: String? by mutableStateOf(null)
        private set
    var fehler: String? by mutableStateOf(null)
        private set
    /** [fehler] is from creating a code, not from adding a contact: it belongs to that card. */
    var erstellt by mutableStateOf(false)
        private set

    private inline fun <T> lauf(erstellen: Boolean = false, block: () -> T): T {
        laeuft = true
        erstellt = erstellen
        meldung = null
        fehler = null
        try {
            return block()
        } finally {
            laeuft = false
        }
    }

    suspend fun qrErzeugen() {
        try {
            eigenerQr = klient.eigenerKontaktQr()
            qrGueltigBisMs = System.currentTimeMillis() + 15 * 60 * 1000
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            fehler = Fehlertext.von(e)
        }
    }

    /** Scanned contact QR. Photo/screenshot → contact, but not verified. */
    suspend fun qrGescannt(text: String, ausFoto: Boolean): Boolean {
        if (laeuft) return false
        return lauf {
            try {
                val k = klient.kontaktQrScannen(text, ausFoto)
                meldung = if (ausFoto && k.zustand != Kontaktzustand.VERIFIZIERT) {
                    "${k.name} ist jetzt ein Kontakt, aber nicht verifiziert: Ein Foto oder Screenshot des QR-Codes beweist nicht, dass ihr euch gegenübersteht. Vergleicht die Sicherheitsnummer, um zu verifizieren."
                } else {
                    "${k.name} ist jetzt ein verifizierter Kontakt."
                }
                true
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                fehler = Fehlertext.von(e, "Das ist kein Kontakt-QR-Code von mmd. chat.")
                false
            }
        }
    }

    suspend fun perName(eingabe: String) {
        val n = eingabe.trim().lowercase()
        if (n.isEmpty() || laeuft) return
        lauf {
            try {
                val k = klient.kontaktAnfragen(n)
                meldung = "Anfrage an ${k.name} gesendet. ${k.name} steht schon in deinen Kontakten (unverifiziert)."
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                fehler = Fehlertext.von(e, "Die Anfrage konnte nicht gesendet werden.")
            }
        }
    }

    /**
     * Any scanned QR code (FE-16): an invite link is redeemed and never verifies, everything
     * else is read as the personal contact QR.
     */
    suspend fun gescannt(text: String, ausFoto: Boolean, jetztMs: Long = System.currentTimeMillis()): Boolean {
        if (laeuft) return false
        val l = einladungslinkLesen(text) ?: return qrGescannt(text, ausFoto)
        erstellt = false
        meldung = null
        fehler = null
        when {
            l.art == Einladungsart.KONTO -> fehler = "Diese Einladung ist für ein neues Konto. Auf diesem Gerät gibt es schon eins."
            l.ablaufMs.toLong() <= jetztMs -> fehler = "Dieser Einladungscode ist abgelaufen. Bitte deinen Kontakt um einen neuen."
            codeEinloesen(l.code) -> {
                meldung = "$meldung Eine Einladung verifiziert nicht: Vergleicht dafür die Sicherheitsnummer."
                return true
            }
        }
        return false
    }

    suspend fun codeEinloesen(eingabe: String): Boolean {
        var c = Codes.bereinigen(eingabe)
        val i = c.indexOf("#kontakt=")
        if (i >= 0) c = c.substring(i + "#kontakt=".length)
        if (c.isEmpty() || laeuft) return false
        return lauf {
            try {
                val k = klient.kontaktcodeEinloesen(c)
                meldung = "${k.name} ist jetzt dein Kontakt."
                true
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                fehler = Fehlertext.von(e, "Der Code konnte nicht eingelöst werden.")
                false
            }
        }
    }

    suspend fun codeErstellen() {
        if (laeuft) return
        lauf(erstellen = true) {
            try {
                code = klient.kontaktcodeErstellen()
                codeGueltigBisMs = System.currentTimeMillis() + 24 * 3600 * 1000
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                fehler = Fehlertext.von(e, "Der Code konnte nicht erstellt werden.")
            }
        }
    }

    val codeLink: String? get() = code?.let { einladungslinkBauen(Einladungsart.KONTAKT, it) }

    suspend fun annehmen(a: AnfrageAnsicht) {
        lauf {
            try {
                val k = klient.anfrageAnnehmen(a.gruppe)
                meldung = "${k.name} ist jetzt dein Kontakt."
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                fehler = Fehlertext.von(e, "Das hat nicht geklappt.")
            }
        }
    }

    suspend fun ablehnen(a: AnfrageAnsicht) {
        lauf {
            try {
                klient.anfrageAblehnen(a.gruppe)
                meldung = "Anfrage von ${a.name} abgelehnt."
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                fehler = Fehlertext.von(e, "Das hat nicht geklappt.")
            }
        }
    }
}

/** Safety number of a contact. Only a live camera scan verifies; a photo never does. */
class SicherheitsnummerModell(private val klient: Klient, val gruppe: String, val name: String) {
    var ansicht: SicherheitsnummerAnsicht? by mutableStateOf(null)
        private set
    var meldung: String? by mutableStateOf(null)
        private set
    var fehler: String? by mutableStateOf(null)
        private set

    suspend fun laden() {
        fehler = fehlerVon("Die Sicherheitsnummer konnte nicht berechnet werden.") { ansicht = klient.sicherheitsnummer(gruppe) }
    }

    /** Returns true when the scan is finished (stop the camera). */
    suspend fun gescannt(text: String, ausFoto: Boolean): Boolean {
        meldung = null
        fehler = null
        if (ausFoto) {
            fehler = "Ein Foto oder Screenshot reicht zum Verifizieren nicht. Scanne den QR-Code mit der Kamera oder vergleicht die Ziffern."
            return false
        }
        try {
            when (klient.sicherheitsnummerScannen(gruppe, text)) {
                QrPruefung.PASST -> {
                    meldung = "$name ist jetzt verifiziert."
                    return true
                }
                QrPruefung.EIGENER -> fehler = "Das ist dein eigener QR-Code. Scanne den QR-Code auf dem Gerät deines Kontakts."
                QrPruefung.FALSCH -> fehler = "Die Sicherheitsnummern stimmen nicht überein. Prüft, ob ihr den richtigen Kontakt vor euch habt."
                QrPruefung.UNBEKANNT -> fehler = "Das ist kein Sicherheitsnummer-QR-Code von mmd. chat."
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            fehler = Fehlertext.von(e)
        }
        return false
    }

    suspend fun alsVerifiziert(): Boolean {
        val f = fehlerVon { klient.alsVerifiziertMarkieren(gruppe) }
        if (f == null) meldung = "$name ist jetzt verifiziert." else fehler = f
        return f == null
    }
}

/** Group info and management. */
class GruppeModell(private val klient: Klient, val id: String) {
    var gruppe: GruppeAnsicht? by mutableStateOf(null)
        private set
    var laeuft by mutableStateOf(false)
        private set
    var fehler: String? by mutableStateOf(null)
        private set

    val ichBinAdmin: Boolean get() = gruppe?.admin ?: false
    val aktiv: Boolean get() = !(gruppe?.verlassen ?: true)
    val einzigerAdmin: Boolean
        get() {
            val g = gruppe ?: return false
            if (!g.admin) return false
            return g.mitglieder.count { it.admin } == 1 && g.mitglieder.size > 1
        }

    val mitgliederTitel: String
        get() {
            val n = gruppe?.mitglieder?.size ?: 0
            return if (n == 1) "1 Mitglied" else "$n Mitglieder"
        }

    suspend fun laden() {
        fehlerVon { gruppe = klient.gruppe(id) }?.let { fehler = it }
    }

    /** Runs a group action; true on success. */
    suspend fun aktion(arbeit: suspend (Klient, String) -> Unit): Boolean {
        if (laeuft) return false
        laeuft = true
        fehler = null
        val f = fehlerVon { arbeit(klient, id) }
        laeuft = false
        if (f != null) {
            fehler = f
            return false
        }
        laden()
        return true
    }
}

/** New group or adding members: contact selection. */
class GruppeWahl(private val klient: Klient, val bestehend: GruppeAnsicht? = null) {
    var name by mutableStateOf("")
    var kontakte: List<KontaktAnsicht> by mutableStateOf(emptyList())
        private set
    val gewaehlt: SnapshotStateList<String> = mutableStateListOf()
    var suche by mutableStateOf("")
    var laeuft by mutableStateOf(false)
        private set
    var fehler: String? by mutableStateOf(null)
        private set
    /** Contacts are there; before that the screen shows skeleton rows (AE-23). */
    var geladen by mutableStateOf(false)
        private set

    val frei: Int get() = Texte.MAX_MITGLIEDER - (bestehend?.mitglieder?.size ?: 1)

    val sichtbar: List<KontaktAnsicht>
        get() {
            val t = suche.trim().lowercase()
            return if (t.isEmpty()) kontakte else kontakte.filter { it.name.lowercase().contains(t) }
        }

    suspend fun laden() {
        val mitglieder = bestehend?.mitglieder?.map { it.name }?.toSet() ?: emptySet()
        kontakte = (versuch { klient.kontakte() } ?: emptyList()).filter { it.name !in mitglieder }.sortedBy { it.name }
        geladen = true
    }

    fun umschalten(k: KontaktAnsicht) {
        if (k.zustand == Kontaktzustand.SCHLUESSEL_GEAENDERT) return
        if (k.gruppe in gewaehlt) gewaehlt.remove(k.gruppe) else if (gewaehlt.size < frei) gewaehlt.add(k.gruppe)
    }

    /** Returns the group id when done. */
    suspend fun ausfuehren(): String? {
        if (gewaehlt.isEmpty()) {
            fehler = "Wähle mindestens einen Kontakt aus."
            return null
        }
        if (gewaehlt.size > frei) {
            fehler = "Eine Gruppe hat höchstens 50 Mitglieder."
            return null
        }
        laeuft = true
        fehler = null
        try {
            val b = bestehend
            if (b != null) {
                klient.gruppeMitgliederHinzufuegen(b.gruppe, gewaehlt.toList())
                return b.gruppe
            }
            return klient.gruppeAnlegen(name.trim().take(Texte.MAX_GRUPPENNAME), gewaehlt.toList()).gruppe
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            fehler = Fehlertext.von(e)
            return null
        } finally {
            laeuft = false
        }
    }
}

/** What tapping a group member offers (AE-28), in the member list and at the sender name. */
enum class Mitgliedsaktion(val text: String) {
    HINZUFUEGEN("Als Kontakt hinzufügen"),
    ANGEFRAGT("Angefragt"),
    ANNEHMEN("Anfrage annehmen"),
    OEFFNEN("Chat öffnen"),
    ;

    companion object {
        /** null = nothing to offer: self, blocked, or another account named like a contact. */
        fun von(stand: Mitgliedsstand): Mitgliedsaktion? = when (stand) {
            is Mitgliedsstand.Keiner -> HINZUFUEGEN
            is Mitgliedsstand.Angefragt -> ANGEFRAGT
            is Mitgliedsstand.FragtAn -> ANNEHMEN
            is Mitgliedsstand.Kontakt -> OEFFNEN
            is Mitgliedsstand.Selbst, is Mitgliedsstand.Blockiert, is Mitgliedsstand.Namensgleich -> null
        }
    }
}

/**
 * Requests and acceptances under way, by the member's identity: shared by every dialog, because
 * closing one does not stop its request.
 */
private object Mitgliedslaeufe {
    var laufend by mutableStateOf(emptySet<String>())
}

/** One group member as a possible contact (AE-28). */
class MitgliedModell(private val klient: Klient, private val gruppe: String, private val identitaet: String) {
    var mitglied: MitgliedAnsicht? by mutableStateOf(null)
        private set
    val laeuft: Boolean get() = identitaet in Mitgliedslaeufe.laufend
    var meldung: String? by mutableStateOf(null)
        private set
    var fehler: String? by mutableStateOf(null)
        private set

    val aktion: Mitgliedsaktion? get() = mitglied?.let { Mitgliedsaktion.von(it.stand) }

    /** The server named another key than the group: shown as a warning, nothing was sent. */
    val warnung: Boolean get() = fehler?.startsWith(WARNBEGINN) == true

    suspend fun laden() {
        fehlerVon {
            mitglied = klient.gruppe(gruppe).mitglieder.firstOrNull { it.identitaet == identitaet }
            if (mitglied == null) fehler = "Diese Person ist nicht mehr in der Gruppe."
        }?.let { fehler = it }
    }

    /** Runs the offered action; returns the chat to open, if that was it. */
    suspend fun ausfuehren(): String? {
        val m = mitglied ?: return null
        when (val s = m.stand) {
            is Mitgliedsstand.Kontakt -> return s.chat
            is Mitgliedsstand.Keiner -> lauf(m, "Anfrage an ${m.name} gesendet.") { klient.mitgliedAnfragen(gruppe, identitaet) }
            is Mitgliedsstand.FragtAn -> lauf(m, "${m.name} ist jetzt dein Kontakt.") { klient.anfrageAnnehmen(s.anfrage) }
            else -> Unit
        }
        return null
    }

    private suspend fun lauf(gesehen: MitgliedAnsicht, erfolg: String, arbeit: suspend () -> Unit) {
        if (laeuft) return
        Mitgliedslaeufe.laufend += identitaet
        meldung = null
        fehler = null
        // Closing the dialog must not stop a request on its way.
        try {
            withContext(NonCancellable) {
                // Another dialog may have finished the same request meanwhile.
                laden()
                if (fehler != null || mitglied?.stand != gesehen.stand) return@withContext
                val f = fehlerVon { arbeit() }
                laden()
                if (f == null) meldung = erfolg else fehler = f
            }
        } finally {
            Mitgliedslaeufe.laufend -= identitaet
        }
    }

    private companion object {
        /** Start of the core's text for a key mismatch (`beziehung/aufbau.rs`). */
        const val WARNBEGINN = "Achtung:"
    }
}
