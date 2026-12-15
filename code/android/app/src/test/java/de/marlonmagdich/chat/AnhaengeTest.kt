package de.marlonmagdich.chat

import de.marlonmagdich.chat.logik.Anhangauswahl
import de.marlonmagdich.chat.logik.Auswahlanhang
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** AE-21: preview selection – total limit (klient core), remove, summary. */
class AnhaengeTest {
    private val mb = 1024 * 1024

    private fun bild(groesse: Int) = Auswahlanhang("bild.jpg", "image/jpeg", ByteArray(groesse), null)

    @Test
    fun gesamtgroesseUndEntfernen() {
        var a = Anhangauswahl(listOf(bild(10 * mb), bild(10 * mb), bild(6 * mb)), einmal = false)
        assertEquals("3 Bilder · 26,0 MB", a.zusammenfassung)
        assertEquals("Die Auswahl ist zusammen zu groß (26,0 MB). Erlaubt sind höchstens 25 MB pro Sendung.", a.problem)
        assertFalse(a.sendbar)
        a = a.ohne(a.anhaenge[2].id)
        assertNull(a.problem)
        assertTrue(a.sendbar)
        assertEquals("2 Bilder · 20,0 MB", a.zusammenfassung)
        a = a.ohne(a.anhaenge[0].id).let { it.ohne(it.anhaenge[0].id) }
        assertFalse(a.sendbar)
        assertEquals("Es ist nichts ausgewählt.", a.problem)
    }

    @Test
    fun gemischt() {
        val a = Anhangauswahl(listOf(bild(1000), Auswahlanhang("a.pdf", "application/pdf", ByteArray(2048), null)), einmal = true)
        assertEquals("2 Anhänge · 2 KB", a.zusammenfassung)
        assertTrue(a.copy(einmal = false).anhaenge.size == 2)
    }
}
