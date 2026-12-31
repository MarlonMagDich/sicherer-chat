package de.marlonmagdich.chat.logik

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.klient.Klient
import uniffi.klient.Staerke
import uniffi.klient.Vorschlag
import uniffi.klient.nameGueltig
import uniffi.klient.passphraseErzeugen
import uniffi.klient.passphraseStaerke
import kotlin.random.Random

/**
 * Recall check of the passphrase: two random word positions plus the number, in random order;
 * answers compared trimmed and case-insensitive.
 */
class Abfrage(v: Vorschlag, woerter: Int = 2, zufall: Random = java.security.SecureRandom().let { s -> Random(s.nextLong()) }) {
    data class Frage(val id: Int, val text: String, internal val antwort: String)

    val fragen: List<Frage>

    init {
        val positionen = v.woerter.indices.shuffled(zufall).take(woerter)
        val f = positionen.map { i ->
            Frage(i, "Was ist das ${ORDNUNGSZAHLEN[minOf(i, ORDNUNGSZAHLEN.size - 1)]} Wort?", v.woerter[i])
        }.toMutableList()
        f.add(zufall.nextInt(0, f.size + 1), Frage(-1, "Welche Zahl ist enthalten?", v.zahl))
        fragen = f
    }

    /** All answers (by question id) correct; at least two questions. */
    fun bestanden(antworten: Map<Int, String>): Boolean =
        fragen.size >= 2 && fragen.all { richtig(antworten[it.id] ?: "", it.antwort) }

    companion object {
        val ORDNUNGSZAHLEN = listOf(
            "erste", "zweite", "dritte", "vierte", "fünfte", "sechste", "siebte",
            "achte", "neunte", "zehnte", "elfte", "zwölfte",
        )

        fun richtig(eingabe: String, antwort: String) = eingabe.trim().lowercase() == antwort.lowercase()
    }
}

/**
 * Registration steps (port of the iOS `Registrierung`, BA-16 content): notification question →
 * notes → form (invite, name, generated passphrase) → recall check → account.
 */
class Registrierung(
    private val klient: Klient,
    private val bereich: CoroutineScope,
    einladung: String = "",
    /** Checks the waiting invite link now and returns its code; null = expired (FE-15). */
    private val linkAktuell: (() -> String?)? = null,
) {
    enum class Schritt { FRAGE, HINWEISE, FORMULAR, ABFRAGE }

    sealed interface NamePruefung {
        data object Leer : NamePruefung
        data object Ungueltig : NamePruefung
        data object Pruefen : NamePruefung
        data object Frei : NamePruefung
        data object Vergeben : NamePruefung
        data class Fehler(val text: String) : NamePruefung
    }

    var schritt by mutableStateOf(Schritt.FRAGE)
    var einladung by mutableStateOf(einladung)
        private set
    var name by mutableStateOf("")
        private set
    var namePruefung: NamePruefung by mutableStateOf(NamePruefung.Leer)
        private set
    var vorschlag: Vorschlag by mutableStateOf(passphraseErzeugen())
        private set
    var verstanden by mutableStateOf(false)
    var abfrage: Abfrage? by mutableStateOf(null)
        private set
    val antworten = mutableStateMapOf<Int, String>()
    var laeuft by mutableStateOf(false)
        private set
    var fehler: String? by mutableStateOf(null)
        internal set // screen tests set it directly (BA-29)

    private var pruefAuftrag: Job? = null

    val nameNormal: String get() = name.trim().lowercase()

    fun nameSetzen(n: String) {
        if (n == name) return
        name = n
        namePruefen()
    }

    fun einladungSetzen(e: String) {
        if (e == einladung) return
        einladung = e
        namePruefen()
    }

    /** Code filled in from an invite link (FE-15). */
    private var ausLink: String? = einladung.ifEmpty { null }

    /** The waiting invite link changed; null = expired: its code leaves the field, a typed one stays. */
    fun linkUebernehmen(code: String?) {
        if (code != null) {
            einladungSetzen(code)
        } else if (ausLink != null && einladung == ausLink) {
            einladungSetzen("")
            if (schritt == Schritt.ABFRAGE && !laeuft) schritt = Schritt.FORMULAR
        }
        ausLink = code
    }

    /** Before every step that uses the code: false = the code from the link expired and was removed. */
    private fun linkGilt(): Boolean {
        val pruefen = linkAktuell ?: return true
        if (ausLink == null || einladung != ausLink) return true
        linkUebernehmen(pruefen())
        return ausLink != null
    }

    val nameInfo: Pair<String, Ton>
        get() = when (val p = namePruefung) {
            NamePruefung.Leer -> "Unter diesem Namen finden dich deine Kontakte." to Ton.LEISE
            NamePruefung.Ungueltig -> "3–32 Zeichen: Kleinbuchstaben, Ziffern, Punkt und Unterstrich." to Ton.SCHLECHT
            NamePruefung.Pruefen -> "Wird geprüft …" to Ton.LEISE
            NamePruefung.Frei -> "Verfügbar." to Ton.GUT
            NamePruefung.Vergeben -> "Schon vergeben." to Ton.SCHLECHT
            is NamePruefung.Fehler -> p.text.ifEmpty { "Prüfung nicht möglich." } to Ton.SCHLECHT
        }

    val weiterMoeglich: Boolean
        get() = !laeuft && verstanden && nameGueltig(nameNormal) && namePruefung != NamePruefung.Vergeben &&
            einladung.isNotBlank()

    val abfrageVollstaendig: Boolean
        get() = abfrage?.fragen?.all { (antworten[it.id] ?: "").isNotBlank() } ?: false

    fun neuerVorschlag() {
        vorschlag = passphraseErzeugen()
        verstanden = false
    }

    /** „Weiter“ in the form: fresh questions. */
    fun zurAbfrage() {
        if (!weiterMoeglich || !linkGilt()) return
        fehler = null
        abfrage = Abfrage(vorschlag)
        antworten.clear()
        schritt = Schritt.ABFRAGE
    }

    /** „Passphrase noch einmal zeigen“. */
    fun zurueckZumFormular() {
        schritt = Schritt.FORMULAR
    }

    /** „Prüfen und Konto erstellen“: true when the account exists (store unlocked). */
    suspend fun pruefenUndErstellen(): Boolean {
        val a = abfrage ?: return false
        if (!abfrageVollstaendig || laeuft || !linkGilt()) return false
        if (!a.bestanden(antworten)) {
            fehler = "Mindestens eine Antwort stimmt nicht. Schau dir deine Passphrase noch einmal an und speichere sie sicher."
            schritt = Schritt.FORMULAR
            return false
        }
        laeuft = true
        try {
            klient.registrieren(nameNormal, einladungNormal, vorschlag.text)
            versuch { klient.einstellungenSetzen(klient.einstellungen().copy(einfuehrungOffen = true)) }
            return true
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (e: Exception) {
            if (Fehlertext.code(e) == "vergeben") namePruefung = NamePruefung.Vergeben
            fehler = Fehlertext.von(e, "Das Konto konnte nicht erstellt werden. Bitte erneut versuchen.")
            schritt = Schritt.FORMULAR
            return false
        } finally {
            laeuft = false
        }
    }

    /** Invite code from a pasted link (`…#einladung=CODE`) or the bare code. */
    val einladungNormal: String
        get() {
            val t = Codes.bereinigen(einladung)
            val i = t.indexOf("#einladung=")
            return if (i >= 0) t.substring(i + "#einladung=".length) else t
        }

    private fun namePruefen() {
        pruefAuftrag?.cancel()
        val n = nameNormal
        if (n.isEmpty()) {
            namePruefung = NamePruefung.Leer
            return
        }
        if (!nameGueltig(n)) {
            namePruefung = NamePruefung.Ungueltig
            return
        }
        val code = einladungNormal
        if (code.isEmpty()) {
            namePruefung = NamePruefung.Leer
            return
        }
        namePruefung = NamePruefung.Pruefen
        pruefAuftrag = bereich.launch {
            delay(400)
            val ergebnis = try {
                if (klient.nameFrei(n, code)) NamePruefung.Frei else NamePruefung.Vergeben
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                NamePruefung.Fehler(Fehlertext.von(e, ""))
            }
            if (n == nameNormal) namePruefung = ergebnis
        }
    }
}

/**
 * New device joins an existing account: show QR → wait for the old device → set this device's
 * passphrase.
 */
class Koppeln(private val klient: Klient, private val bereich: CoroutineScope) {
    enum class Phase { CODE, ABGELAUFEN, PASSPHRASE }

    var phase by mutableStateOf(Phase.CODE)
        private set
    var qr: String? by mutableStateOf(null)
        private set
    var gueltigBisMs: Long? by mutableStateOf(null)
        private set
    var passphrase by mutableStateOf("")
    var wiederholung by mutableStateOf("")
    var verstanden by mutableStateOf(false)
    var laeuft by mutableStateOf(false)
        private set
    var fehler: String? by mutableStateOf(null)
        private set

    private var warten: Job? = null

    val staerke: Staerke? get() = if (passphrase.isEmpty()) null else passphraseStaerke(passphrase)
    val staerkeText: String get() = staerke?.text ?: "Mindestens 12 Zeichen, am besten mehrere zufällige Wörter."
    val stimmtNichtUeberein: Boolean get() = wiederholung.isNotEmpty() && wiederholung != passphrase
    val abschliessenMoeglich: Boolean
        get() = !laeuft && (staerke?.stufe?.toInt() ?: 0) >= 2 && passphrase == wiederholung && verstanden

    private val sonst = "Die Verbindung hat nicht geklappt. Bitte versuche es noch einmal."

    /** Shows a fresh code and waits for the existing device. */
    fun starten() {
        warten?.cancel()
        fehler = null
        phase = Phase.CODE
        try {
            qr = klient.kopplungStarten()
            gueltigBisMs = System.currentTimeMillis() + 10 * 60 * 1000
        } catch (e: Exception) {
            qr = null
            fehler = Fehlertext.von(e, sonst)
            return
        }
        warten = bereich.launch {
            try {
                phase = if (klient.kopplungAbwarten()) Phase.PASSPHRASE else Phase.ABGELAUFEN
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                fehler = Fehlertext.von(e, sonst)
                phase = Phase.ABGELAUFEN
            }
        }
    }

    fun abbrechen() {
        warten?.cancel()
        klient.kopplungAbbrechen()
    }

    /** „Gerät verbinden“: true when this device is part of the account and unlocked. */
    suspend fun abschliessen(): Boolean {
        if (!abschliessenMoeglich) return false
        laeuft = true
        fehler = null
        return try {
            klient.kopplungAbschliessen(passphrase)
            true
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (e: Exception) {
            fehler = Fehlertext.von(e, sonst)
            phase = Phase.ABGELAUFEN
            false
        } finally {
            laeuft = false
        }
    }
}
