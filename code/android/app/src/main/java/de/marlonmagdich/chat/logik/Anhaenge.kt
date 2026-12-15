package de.marlonmagdich.chat.logik

import uniffi.klient.anhaengePruefen
import java.util.UUID

/** One attachment waiting in the preview before sending (AE-21). */
class Auswahlanhang(
    val name: String,
    /** MIME type. */
    val typ: String,
    val inhalt: ByteArray,
    /** Thumbnail as data URL (≤ 12 000 characters) or null. */
    val vorschau: String?,
    val id: String = UUID.randomUUID().toString(),
) {
    val istBild get() = Texte.istBild(typ)
    val groesse get() = inhalt.size.toLong()
}

/**
 * Preview of picked images/files/camera photos (R-35): check, remove single items, toggle
 * einmal, then send all at once (≤ 25 MB together, checked by the klient core).
 */
data class Anhangauswahl(val anhaenge: List<Auswahlanhang>, val einmal: Boolean) {
    fun ohne(id: String) = copy(anhaenge = anhaenge.filterNot { it.id == id })

    fun mit(neu: List<Auswahlanhang>) = copy(anhaenge = anhaenge + neu)

    val gesamt: Long get() = anhaenge.sumOf { it.groesse }

    /** German reason why this selection cannot be sent, or null. */
    val problem: String? get() = anhaengePruefen(anhaenge.map { it.groesse.toULong() })

    /** „3 Bilder · 4,2 MB“ / „1 Anhang · 120 KB“. */
    val zusammenfassung: String
        get() {
            val n = anhaenge.size
            val wort = if (anhaenge.all { it.istBild }) (if (n == 1) "Bild" else "Bilder") else (if (n == 1) "Anhang" else "Anhänge")
            return "$n $wort · ${Texte.groesse(gesamt)}"
        }

    val sendbar: Boolean get() = anhaenge.isNotEmpty() && problem == null
}
