package de.marlonmagdich.chat

import de.marlonmagdich.chat.logik.Sichtbarkeit
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** AE-20: who a screenshot concerns. */
class SichtbarkeitTest {
    @Test
    fun offenerChatGewinnt() {
        val s = Sichtbarkeit()
        assertNull(s.ziel)
        s.zeileSichtbar("b", "Chatliste")
        s.zeileSichtbar("a", "Chatliste")
        assertEquals(Sichtbarkeit.Ziel(listOf("a", "b"), "Chatliste"), s.ziel)
        s.chatOffen("a", "anna", false)
        assertEquals(Sichtbarkeit.Ziel(listOf("a"), "Chat mit anna"), s.ziel)
        s.chatZu("x")
        assertEquals(listOf("a"), s.ziel?.gruppen)
        s.chatZu("a")
        s.zeileWeg("b")
        assertEquals(Sichtbarkeit.Ziel(listOf("a"), "Chatliste"), s.ziel)
    }

    @Test
    fun listeWechselt() {
        val s = Sichtbarkeit()
        s.zeileSichtbar("a", "Chatliste")
        s.zeileSichtbar("k", "Kontaktliste")
        assertEquals(Sichtbarkeit.Ziel(listOf("k"), "Kontaktliste"), s.ziel)
        s.chatOffen("g", "Familie", true)
        assertEquals("Gruppe Familie", s.ziel?.beschreibung)
    }
}
