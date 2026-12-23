package de.marlonmagdich.chat.logik

import uniffi.klient.Chatart
import uniffi.klient.Chatzeile
import uniffi.klient.Geraetestufe
import uniffi.klient.KlientFehler
import uniffi.klient.Kontaktzustand
import uniffi.klient.TorFehlerart
import uniffi.klient.TorStatus
import uniffi.klient.geraetestufeText
import java.text.NumberFormat
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

/** Addresses of the service (same as the iOS app). */
object Adressen {
    /** Onion service of the server (BA-20, docs/konzept.md). */
    const val ONION = "zq3t42sqseby7yya6yag4jkbx3w2dbkuvlwfxwslgs6tebhsemizvvad.onion"
    const val WEBSEITE = "https://chat.marlonmagdich.de"
    const val DATENSCHUTZ = "$WEBSEITE/datenschutz.html"
    const val IMPRESSUM = "$WEBSEITE/impressum.html"
    const val NUTZUNGSBEDINGUNGEN = "$WEBSEITE/nutzungsbedingungen"
    const val SUPPORT = "mailto:support@wannwosaufen.de?subject=Sicherer%20Chat"
}

/** German user-facing text of any error (core errors carry their own German text). */
object Fehlertext {
    const val STANDARD = "Das hat nicht geklappt. Bitte versuche es noch einmal."

    fun von(e: Throwable, sonst: String = STANDARD): String {
        val text = when (e) {
            is KlientFehler.Server -> e.text
            is KlientFehler.Netzwerk -> e.text
            is KlientFehler.Gesperrt -> e.text
            is KlientFehler.Entsperren -> e.text
            is KlientFehler.Eingabe -> e.text
            is KlientFehler.Kopplung -> e.text
            is KlientFehler.Intern -> e.text
            else -> return sonst
        }
        return text.ifEmpty { sonst }
    }

    /** Server error code (`nicht_gefunden`, `vergeben`, …) if any. */
    fun code(e: Throwable): String? = (e as? KlientFehler.Server)?.code
}

/** Runs [block]; rethrows coroutine cancellation, returns null on any other error. */
inline fun <T> versuch(block: () -> T): T? = try {
    block()
} catch (e: kotlinx.coroutines.CancellationException) {
    throw e
} catch (_: Exception) {
    null
}

/** German date/time texts (de-DE), as in the iOS app. */
object Zeit {
    private val deutsch: Locale = Locale.GERMANY
    private fun f(muster: String) = DateTimeFormatter.ofPattern(muster, deutsch)
    private val uhrFormat = f("HH:mm")
    private val kurzFormat = f("dd.MM.yy")
    private val tagFormat = f("dd.MM.yyyy")
    private val langFormat = f("EEEE, d. MMMM yyyy")
    private val tagMonatFormat = f("d. MMMM")
    private val meldeFormat = f("dd.MM., HH:mm")
    private val wochentagUhrFormat = f("EEE, HH:mm")

    var zone: ZoneId = ZoneId.systemDefault()

    private fun zeit(ms: ULong) = Instant.ofEpochMilli(ms.toLong()).atZone(zone)

    /** „14:05“. */
    fun uhr(ms: ULong): String = uhrFormat.format(zeit(ms))

    /** Chat list: today „HH:MM“, else „DD.MM.YY“. */
    fun liste(ms: ULong, heute: LocalDate = LocalDate.now(zone)): String {
        val d = zeit(ms)
        return if (d.toLocalDate() == heute) uhrFormat.format(d) else kurzFormat.format(d)
    }

    /** Date separator in a chat: „Heute“, „Gestern“, „Montag, 7. Dezember 2026“. */
    fun trenner(ms: ULong, heute: LocalDate = LocalDate.now(zone)): String {
        val d = zeit(ms)
        return when (d.toLocalDate()) {
            heute -> "Heute"
            heute.minusDays(1) -> "Gestern"
            else -> langFormat.format(d)
        }
    }

    fun tagMonat(ms: ULong): String = tagMonatFormat.format(zeit(ms))
    fun melde(ms: ULong): String = meldeFormat.format(zeit(ms))

    /** „Do., 14:05“ (validity of a contact code). */
    fun wochentagUhr(ms: ULong): String = wochentagUhrFormat.format(zeit(ms))
    fun tagNummer(ms: ULong): LocalDate = zeit(ms).toLocalDate()

    /** „07.12.2026“ of a day number (days since 1970-01-01 UTC, as `Einladung.ablaufTag`). */
    fun ausTag(tag: Long): String = tagFormat.format(LocalDate.ofEpochDay(tag))
}

/** Shared German texts derived from core values. */
object Texte {
    fun zustand(z: Kontaktzustand): String = when (z) {
        Kontaktzustand.VERIFIZIERT -> "Verifiziert"
        Kontaktzustand.UNVERIFIZIERT -> "Nicht verifiziert"
        Kontaktzustand.SCHLUESSEL_GEAENDERT -> "Schlüssel geändert"
    }

    /** Typing indicator in the chat header: „tippt…“, in groups with the names; null = nobody. */
    fun tippt(namen: List<String>, gruppe: Boolean): String? = when {
        namen.isEmpty() -> null
        !gruppe -> "tippt…"
        namen.size == 1 -> "${namen[0]} tippt…"
        namen.size == 2 -> "${namen[0]} und ${namen[1]} tippen…"
        else -> "${namen.size} Personen tippen…"
    }

    /** „{n} B“ / „{n} KB“ / „{n,n} MB“. */
    fun groesse(bytes: Long): String {
        if (bytes < 1024) return "$bytes B"
        if (bytes < 1024 * 1024) return "${bytes / 1024} KB"
        val nf = NumberFormat.getNumberInstance(Locale.GERMANY).apply {
            minimumFractionDigits = 1
            maximumFractionDigits = 1
        }
        return "${nf.format(bytes.toDouble() / (1024 * 1024))} MB"
    }

    const val MAX_DATEI: Long = 25L * 1024 * 1024
    const val MAX_TEXT = 4000
    const val MAX_MITGLIEDER = 50
    const val MAX_GRUPPENNAME = 60

    /** null if the file may be sent, else the German reason. */
    fun dateiPruefen(groesse: Long): String? = when {
        groesse == 0L -> "Die Datei ist leer."
        groesse > MAX_DATEI -> "Die Datei ist zu groß (${groesse(groesse)}). Erlaubt sind höchstens 25 MB."
        else -> null
    }

    fun istBild(typ: String) = typ.startsWith("image/")

    /** Longest voice message in seconds (R-36). */
    const val MAX_SPRACHE = 300

    /** „0:42“, „4:05“ (minutes:seconds). */
    fun dauer(sekunden: Int): String {
        val s = sekunden.coerceAtLeast(0)
        return "${s / 60}:" + (s % 60).toString().padStart(2, '0')
    }

    /** Recording line: „0:42 · noch 4:18“. */
    fun aufnahme(sekunden: Int) = "${dauer(sekunden)} · noch ${dauer(MAX_SPRACHE - sekunden)}"

    /** Chat list preview line. */
    fun vorschau(c: Chatzeile): String {
        if (c.beendet) return if (c.art == Chatart.GRUPPE) "Nicht mehr Mitglied" else "Chat beendet"
        val n = c.letzte ?: return "Noch keine Nachrichten"
        if (n.system) return n.text
        val praefix = when {
            n.eigen -> "Du: "
            c.art == Chatart.GRUPPE -> "${n.absender ?: "Unbekannt"}: "
            else -> ""
        }
        val d = n.datei
        val inhalt = when {
            n.einmal -> "Einmal-Nachricht"
            n.unbekannt -> "Nachricht einer neueren App-Version"
            d != null && n.text.isEmpty() -> when {
                d.dauer != null -> "Sprachnachricht (${dauer(d.dauer!!.toInt())})"
                istBild(d.typ) -> "Bild"
                else -> "Datei: ${d.name}"
            }
            else -> n.text
        }
        return praefix + inhalt.split(Regex("\\s+")).filter { it.isNotEmpty() }.joinToString(" ")
    }

    /** „Gerät mit Warnung“ / „App (geprüft)“ (core text, BA-21). */
    fun geraetestufe(s: Geraetestufe): String = geraetestufeText(s)

    /** Self-destruct choices (ms) incl. the current value. */
    fun wahl(werte: List<ULong>, aktuell: ULong): List<ULong> =
        if (aktuell in werte) werte else (werte + aktuell).sorted()
}

/** Lines of „Status-Details“ on the troubleshooting screen (D-34). */
object TorAnzeige {
    fun ursache(art: TorFehlerart?): String? = when (art) {
        TorFehlerart.ZEITLIMIT -> "Zeitlimit überschritten (90 Sekunden)"
        TorFehlerart.BLOCKIERT -> "Tor-Netzwerk nicht erreichbar"
        TorFehlerart.START -> "Tor ließ sich nicht starten"
        null -> null
    }

    fun details(s: TorStatus?): List<String> {
        if (s == null) return listOf("Status: unbekannt")
        val z = mutableListOf("Status: ${s.text}", "Fortschritt: ${s.prozent} %")
        ursache(s.art)?.let { z += "Ursache: $it" }
        if (s.details.isNotEmpty()) z += "Meldung: ${s.details}"
        return z
    }
}

/** Colour role of an info line. */
enum class Ton { LEISE, GUT, SCHLECHT }
