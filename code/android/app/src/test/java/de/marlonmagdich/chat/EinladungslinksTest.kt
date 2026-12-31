package de.marlonmagdich.chat

import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.Einladungslinks
import de.marlonmagdich.chat.logik.Linkspeicher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.file.Files

/** Invite links opened with the app (FE-15); same cases as iOS. */
class EinladungslinksTest {
    private class Speicher(var text: String? = null) : Linkspeicher {
        override fun lesen() = text
        override fun schreiben(text: String) { this.text = text }
        override fun loeschen() { text = null }
    }

    private val seite = "https://chat.marlonmagdich.de"
    /** Expires at hour 499584 (2026-12-28). */
    private val code = "003s-z000-0000-0000-0000-0000-0000-0000"
    private val ablauf = 499_584L * 3_600_000

    @Test
    fun gemerktUeberNeustart() {
        val s = Speicher()
        val l = Einladungslinks(s) { ablauf - 1 }
        l.annehmen("$seite/#einladung=$code")
        l.annehmen("$seite/einladung#kontakt=$code")
        assertNull(l.hinweis)
        val neu = Einladungslinks(s) { ablauf - 1 }
        neu.laden()
        assertEquals(code, neu.konto?.code)
        assertEquals(code, neu.kontaktNehmen())
        assertNull("handed over once", neu.kontaktNehmen())
        assertNotNull(s.text)
        neu.kontoVergessen()
        assertNull(s.text)
    }

    @Test
    fun abgelaufenUndUnvollstaendig() {
        val s = Speicher("$seite/einladung#kontakt=$code")
        val l = Einladungslinks(s) { ablauf }
        l.laden()
        assertNull(l.kontakt)
        assertNull("expired: deleted", s.text)
        l.annehmen("$seite/einladung#kontakt=$code")
        assertTrue(l.hinweis!!.contains("abgelaufen"))
        l.annehmen("$seite/einladung#kontakt=abc")
        assertTrue(l.hinweis!!.contains("unvollständig"))
        l.hinweis = null
        l.annehmen("$seite/")
        assertNull("start page without a code only opens the app", l.hinweis)
    }

    @Test
    fun loeschenVerwirftLinks() {
        val s = Speicher()
        val a = AppModell(
            AppModell.Konfiguration("http://127.0.0.1:9", null, Files.createTempDirectory("links").toFile(), linkspeicher = s),
            CoroutineScope(Dispatchers.Unconfined),
        )
        a.linkErhalten("$seite/einladung#kontakt=zzzz-zzzz-zzzz-zzzz-zzzz-zzzz-zzzz-zzzz")
        assertEquals(AppModell.Phase.Willkommen, a.phase)
        assertNotNull(a.links.kontakt)
        assertNotNull(s.text)
        a.zurueckgesetzt(null)
        assertNull(a.links.kontakt)
        assertNull(s.text)
    }
}
