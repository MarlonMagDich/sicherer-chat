package de.marlonmagdich.chat

import de.marlonmagdich.chat.logik.Chatwarnungen
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.klient.Geraetestufe

/** AE-20: banner at the chat top. */
class ChatwarnungenTest {
    @Test
    fun keineWarnung() {
        assertTrue(Chatwarnungen.liste(false, "anna", Geraetestufe.APP, emptyList()).isEmpty())
        assertTrue(Chatwarnungen.liste(false, "anna", null, emptyList()).isEmpty())
    }

    @Test
    fun einzelchat() {
        val w = Chatwarnungen.liste(false, "anna", Geraetestufe.WARNUNG, listOf("anna"))
        assertEquals(listOf("geraet", "bildschirmschutz"), w.map { it.id })
        assertEquals("Dein Kontakt hat keinen Screenshot-Schutz", w[1].titel)
        assertTrue(w[1].text.contains("anna"))
    }

    @Test
    fun gruppe() {
        val w = Chatwarnungen.liste(true, "Familie", Geraetestufe.WARNUNG, listOf("anna", "bert"))
        assertEquals(listOf("bildschirmschutz"), w.map { it.id })
        assertEquals("Ohne Screenshot-Schutz: anna, bert", w[0].titel)
    }
}
