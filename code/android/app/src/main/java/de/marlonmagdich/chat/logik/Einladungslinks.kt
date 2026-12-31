package de.marlonmagdich.chat.logik

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import uniffi.klient.Einladungsart
import uniffi.klient.Einladungslink
import uniffi.klient.einladungslinkBauen
import uniffi.klient.einladungslinkLesen

/** Encrypted place on this device for links that still wait (before registration or unlocking). */
interface Linkspeicher {
    fun lesen(): String?
    fun schreiben(text: String)
    fun loeschen()
}

/**
 * Invite links opened with the app (FE-15). A link is only remembered and later filled in; redeeming
 * always takes a tap of the user. One contact and one registration code can wait at the same time.
 */
class Einladungslinks(private val speicher: Linkspeicher?, private val jetztMs: () -> Long = System::currentTimeMillis) {
    var kontakt: Einladungslink? by mutableStateOf(null)
        private set
    var konto: Einladungslink? by mutableStateOf(null)
        private set
    /** Shown once as a dialog. */
    var hinweis: String? by mutableStateOf(null)

    private fun gueltig(l: Einladungslink) = l.ablaufMs.toLong() > jetztMs()

    /** Links remembered before the app was closed; expired ones are dropped. */
    fun laden() {
        val text = speicher?.lesen() ?: return
        text.lines().mapNotNull(::einladungslinkLesen).filter(::gueltig).forEach(::merken)
        sichern()
    }

    fun annehmen(text: String) {
        val l = einladungslinkLesen(text)
        when {
            l == null -> if ('#' in text || text.startsWith("mmdchat:")) {
                hinweis = "Dieser Einladungslink ist unvollständig. Bitte deinen Kontakt, ihn noch einmal zu schicken."
            }
            !gueltig(l) -> hinweis = ABGELAUFEN
            else -> {
                merken(l)
                sichern()
            }
        }
    }

    /** Hands the contact code to the screen „Per Einladungscode“ and forgets it here. */
    fun kontaktNehmen(): String? {
        val l = kontakt ?: return null
        kontakt = null
        sichern()
        if (gueltig(l)) return l.code
        hinweis = ABGELAUFEN
        return null
    }

    /** Drops waiting codes that expired while the app stayed open, also from the storage, and says so. */
    fun pruefen() {
        val k = kontakt?.takeIf(::gueltig)
        val r = konto?.takeIf(::gueltig)
        if (k == kontakt && r == konto) return
        kontakt = k
        konto = r
        sichern()
        hinweis = ABGELAUFEN
    }

    /** The device has an account: a registration invite is of no use any more. */
    fun kontoVergessen() {
        if (konto == null) return
        konto = null
        sichern()
    }

    fun verwerfen() {
        kontakt = null
        konto = null
        speicher?.loeschen()
    }

    private fun merken(l: Einladungslink) {
        if (l.art == Einladungsart.KONTAKT) kontakt = l else konto = l
    }

    private fun sichern() {
        val offen = listOfNotNull(kontakt, konto)
        if (offen.isEmpty()) speicher?.loeschen() else speicher?.schreiben(offen.joinToString("\n") { einladungslinkBauen(it.art, it.code) })
    }

    private companion object {
        const val ABGELAUFEN = "Dieser Einladungslink ist abgelaufen. Bitte deinen Kontakt um einen neuen."
    }
}
