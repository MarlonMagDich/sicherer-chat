package de.marlonmagdich.chat

import de.marlonmagdich.chat.gestaltung.Tokens
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** Keeps the Compose colours in sync with web/src/stil/tokens.css (dark :root, light media block). */
class TokensTest {
    private val css = File("../../web/src/stil/tokens.css").readText()

    private fun werte(block: String): Map<String, String> =
        Regex("--([a-z-]+):\\s*([^;]+);").findAll(block).associate { it.groupValues[1] to it.groupValues[2].trim() }

    private fun hex(w: String): Pair<Long, Float> {
        Regex("^#([0-9a-fA-F]{6})$").find(w)?.let { return it.groupValues[1].toLong(16) to 1f }
        val m = Regex("^rgb\\((\\d+) (\\d+) (\\d+) / \\.?(\\d+(?:\\.\\d+)?)\\)$").find(w) ?: error("Farbe? $w")
        val (r, g, b) = m.groupValues.drop(1).take(3).map { it.toLong() }
        val a = m.groupValues[4].let { if (it.startsWith("0") || it.contains('.')) it.toFloat() else "0.$it".toFloat() }
        return ((r shl 16) or (g shl 8) or b) to a
    }

    @Test
    fun farbenWieCss() {
        val hellStart = css.indexOf("prefers-color-scheme: light")
        assertTrue(hellStart > 0)
        val dunkel = werte(css.substring(0, hellStart))
        val hell = werte(css.substring(hellStart))
        for ((name, paar) in Tokens.farben) {
            val (d, da) = hex(dunkel.getValue(name))
            val (h, ha) = hex(hell.getValue(name))
            assertEquals("$name dunkel", d, paar.dunkel.rgb)
            assertEquals("$name hell", h, paar.hell.rgb)
            assertEquals("$name dunkel Deckkraft", da, paar.dunkel.deckkraft, 0.001f)
            assertEquals("$name hell Deckkraft", ha, paar.hell.deckkraft, 0.001f)
        }
    }

    @Test
    fun radienWieCss() {
        val d = werte(css)
        assertEquals("${Tokens.RADIUS.toInt()}px", d["radius"])
        assertEquals("${Tokens.RADIUS_KARTE.toInt()}px", d["radius-karte"])
    }
}
