package de.marlonmagdich.chat.logik

import kotlin.math.cos
import kotlin.math.PI
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import uniffi.klient.NachrichtAnsicht
import uniffi.klient.Sendestatus

/**
 * Which input changes reach the core as typing signal (AE-23): every change between empty and
 * filled at once, further typing at most once per second. The core throttles what goes out.
 */
class Tippdrossel {
    private var tippte = false
    private var zeit = 0L

    /** [jetzt] in ms, monotonic: a changed device clock does not hold signals back. */
    fun faellig(tippt: Boolean, jetzt: Long = System.nanoTime() / 1_000_000): Boolean {
        if (tippt == tippte && (!tippt || jetzt - zeit < ABSTAND_MS)) return false
        tippte = tippt
        zeit = jetzt
        return true
    }

    companion object {
        const val ABSTAND_MS = 1_000L
    }
}

/**
 * Whether the history follows its end (AE-27, D-47): new messages and the typing bubble move it
 * only if the user was at the end; opening the chat and sending always do.
 */
class Verlaufsende {
    var folgt by mutableStateOf(true)
        private set

    /** The user scrolled and is now [abstand] away from the end. */
    fun gescrollt(abstand: Int, spiel: Int) {
        folgt = abstand <= spiel
    }

    fun gesendet() {
        folgt = true
    }

    /** The content or the visible height changed: move to the end? */
    fun nachziehen(abstand: Int): Boolean = folgt && abstand > 0

    companion object {
        /** Closer than this (dp/pt) still counts as „at the end“. */
        const val SPIEL = 48
    }
}

/** Typing bubble (AE-27): three dots floating up one after the other. */
object Tipppunkte {
    const val ANZAHL = 3

    /** One round of all dots. */
    const val DAUER_MS = 1_200

    /** Share of the round a dot is on its way up and down, and its delay after the previous one. */
    private const val WEG = 0.5f
    private const val VERSATZ = 0.16f

    /** Height of dot [i] from 0 (rest) to 1 at [phase] (0–1) of the round. */
    fun hoehe(phase: Float, i: Int): Float {
        val p = (phase - i * VERSATZ).mod(1f)
        return if (p >= WEG) 0f else (1 - cos(2 * PI.toFloat() * p / WEG)) / 2
    }
}

/** Pulsing of unsent bubbles and skeleton tiles; with animations switched off one fixed opacity. */
object Pulsieren {
    const val HELL = 1f
    const val DUNKEL = 0.45f
    const val RUHEND = 0.65f

    /** One direction (light → dark). */
    const val DAUER_MS = 800

    /** Opacity to go to: repeatedly to [DUNKEL] and back while pulsing, else once. */
    fun ziel(an: Boolean, ruhig: Boolean): Float = if (!an) HELL else if (ruhig) RUHEND else DUNKEL
}

/**
 * Skeleton shown while content loads (AE-23): the tiles that are about to appear, pulsing.
 * [kacheln]: one entry per tile with the widths of its lines relative to the tile.
 */
enum class Geruestart(val kacheln: List<List<Float>>) {
    /** Rows of a list (chats, contacts, messages to choose from). */
    ZEILEN(listOf(listOf(0.45f, 0.8f), listOf(0.3f, 0.6f), listOf(0.55f, 0.7f), listOf(0.4f, 0.75f))),

    /** Cards (devices, requests, contact detail, settings). */
    KARTEN(listOf(listOf(0.4f, 0.95f, 0.7f), listOf(0.5f, 0.9f, 0.55f), listOf(0.35f, 0.95f, 0.8f))),

    /** Message bubbles, alternating sides. */
    BLASEN(listOf(listOf(0.6f), listOf(0.45f), listOf(0.7f), listOf(0.35f), listOf(0.55f))),
    ;

    companion object {
        /** Spoken text of the whole skeleton. */
        const val TEXT = "Wird geladen"
    }
}

/** Ticks under an own message (AE-23); [text] is spoken, FEHLER is also shown. */
enum class Sendeanzeige(val text: String) {
    SENDET("Wird gesendet"),
    GESENDET("Gesendet"),
    GELESEN("Gelesen"),
    FEHLER("Nicht gesendet"),
    ;

    /** The bubble pulses until the message is out. */
    val pulsiert: Boolean get() = this == SENDET

    companion object {
        /** null for received messages and system lines. */
        fun von(n: NachrichtAnsicht): Sendeanzeige? = when (n.sendestatus) {
            Sendestatus.SENDET -> SENDET
            Sendestatus.GESENDET -> GESENDET
            Sendestatus.GELESEN -> GELESEN
            Sendestatus.FEHLER -> FEHLER
            null -> null
        }
    }
}
