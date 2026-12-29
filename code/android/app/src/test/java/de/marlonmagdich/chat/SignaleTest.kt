package de.marlonmagdich.chat

import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.ChatModell
import de.marlonmagdich.chat.logik.Chatquittungen
import de.marlonmagdich.chat.logik.Entsperren
import de.marlonmagdich.chat.logik.Pulsieren
import de.marlonmagdich.chat.logik.Quittungstexte
import de.marlonmagdich.chat.logik.Sendeanzeige
import de.marlonmagdich.chat.logik.SicherheitsEinstellungen
import de.marlonmagdich.chat.logik.Texte
import de.marlonmagdich.chat.logik.Tippdrossel
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.coroutines.yield
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.klient.Klient
import uniffi.klient.Quittungseinstellung
import uniffi.klient.Sendestatus
import java.nio.file.Files

/** Typing, ticks, pulsing, optimistic sending, start prompt (BA-34/T09); same cases as iOS. */
class SignaleTest {
    /** Every wait in [test] ends after 10 s at the latest; on failure its blocked coroutines are cancelled. */
    private fun begrenzt(test: suspend CoroutineScope.() -> Unit) = runBlocking { withTimeout(10_000, test) }

    @Test
    fun tippdrossel() {
        val d = Tippdrossel()
        assertFalse("nothing typed yet", d.faellig(false, 1_000))
        assertTrue(d.faellig(true, 1_000))
        assertFalse(d.faellig(true, 1_500))
        assertTrue(d.faellig(true, 2_100))
        assertTrue("stop goes out at once", d.faellig(false, 2_200))
        assertFalse(d.faellig(false, 9_000))
    }

    @Test
    fun tipptText() {
        assertNull(Texte.tippt(emptyList(), true))
        assertEquals("tippt…", Texte.tippt(listOf("jonas"), false))
        assertEquals("jonas tippt…", Texte.tippt(listOf("jonas"), true))
        assertEquals("jonas und mia tippen…", Texte.tippt(listOf("jonas", "mia"), true))
        assertEquals("3 Personen tippen…", Texte.tippt(listOf("a", "b", "c"), true))
    }

    @Test
    fun haken() {
        val erwartet = mapOf(
            Sendestatus.SENDET to "Wird gesendet", Sendestatus.GESENDET to "Gesendet",
            Sendestatus.GELESEN to "Gelesen", Sendestatus.FEHLER to "Nicht gesendet",
        )
        for ((status, text) in erwartet) {
            val a = Sendeanzeige.von(SignalKlient.nachricht("n", "x", status))
            assertEquals(text, a?.text)
            assertEquals(text, status == Sendestatus.SENDET, a?.pulsiert)
        }
        assertNull(Sendeanzeige.von(SignalKlient.nachricht("n", "x", null)))
    }

    @Test
    fun pulsierenOhneBewegung() {
        assertEquals(Pulsieren.DUNKEL, Pulsieren.ziel(an = true, ruhig = false))
        assertEquals("reduce motion: one fixed opacity", Pulsieren.RUHEND, Pulsieren.ziel(an = true, ruhig = true))
        assertEquals(Pulsieren.HELL, Pulsieren.ziel(an = false, ruhig = true))
    }

    /** The message shows (pulsing) and the field is free while the core still holds the first one. */
    @Test
    fun optimistischSenden() = begrenzt {
        val k = SignalKlient()
        val chat = ChatModell(k, "g")
        chat.entwurf = "Eins"
        val eins = launch { chat.senden() }
        while (chat.anzeige.isEmpty()) yield()
        assertEquals("", chat.entwurf)
        assertTrue(ChatModell.istVorlaeufig(chat.anzeige[0]))
        assertEquals(true, Sendeanzeige.von(chat.anzeige[0])?.pulsiert)
        chat.entwurf = "Zwei"
        assertTrue("the next message can be sent right away", chat.sendenMoeglich)
        chat.senden()
        assertEquals(listOf("Eins", "Zwei"), chat.anzeige.map { it.text })
        k.freigabe.send(Unit)
        k.freigabe.send(Unit)
        eins.join()
        assertEquals("in order, no doubles", listOf("kern-0", "kern-1"), chat.anzeige.map { it.id })
        assertEquals(listOf("Eins", "Zwei"), chat.anzeige.map { it.text })
    }

    /** Refused by the core: the text returns to the field, before anything typed since. */
    @Test
    fun abgelehntKommtZurueck() = begrenzt {
        val k = SignalKlient().apply { sendeFehler = true }
        val chat = ChatModell(k, "g")
        chat.entwurf = "Eins"
        val t = launch { chat.senden() }
        while (chat.anzeige.isEmpty()) yield()
        chat.entwurf = "danach"
        k.freigabe.send(Unit)
        t.join()
        assertEquals("Eins\ndanach", chat.entwurf)
        assertTrue(chat.anzeige.isEmpty())
        assertNotNull(chat.fehler)
    }

    /** AE-23: biometrics by itself once per lock screen, only when set up, not after „Jetzt sperren“. */
    @Test
    fun startabfrage() {
        val k = SignalKlient()
        assertFalse("not set up", Entsperren(k).startabfrage(false))
        k.wege = listOf(SignalKlient.geraeteweg())
        val e = Entsperren(k)
        assertFalse(e.startabfrage(true))
        assertTrue(e.startabfrage(false))
        assertFalse("a cancelled prompt does not come back by itself", e.startabfrage(false))
        e.verlassen()
        assertTrue("again after leaving the app", e.startabfrage(false))
    }

    /** An event of another chat right after must not hide the change of the open one. */
    @Test
    fun chatStaende() {
        val a = AppModell(
            AppModell.Konfiguration(server = "http://127.0.0.1:9", onion = null, verzeichnis = Files.createTempDirectory("signale").toFile()),
            CoroutineScope(Dispatchers.Default),
        )
        a.meldenChat("offen")
        a.meldenChat("anderer")
        assertEquals(1, a.chatStaende["offen"])
        a.meldenChat("offen")
        assertEquals(2, a.chatStaende["offen"])
        assertEquals(1, a.chatStaende["anderer"])
    }

    @Test
    fun quittungenJeChat() = begrenzt {
        assertEquals(listOf("Standard (aus)", "An", "Aus"), Quittungstexte.wahl(false).map { it.second })
        val k = SignalKlient().apply { global = false }
        val m = Chatquittungen(k, "g")
        m.laden()
        assertEquals(Quittungseinstellung(false, null, false), m.einstellung)
        m.setzen(true)
        assertEquals(true, k.wahl)
        assertEquals(Quittungseinstellung(true, true, false), m.einstellung)
        m.setzen(null)
        assertNull(k.wahl)
        assertEquals("follows the global switch again", false, m.einstellung?.an)
    }

    /** A refresh of one chat's setting that began before a save finished never undoes the new choice. */
    @Test
    fun quittungenJeChatUeberlappend() = begrenzt {
        val k = SignalKlient().apply { global = false }
        val m = Chatquittungen(k, "g")
        m.laden()
        assertNull(m.einstellung?.eigeneWahl)

        // The refresh ends after the save.
        val sperre = CompletableDeferred<Unit>()
        k.chatLesesperre = sperre
        val alte = launch { m.laden() }
        while (k.chatLesungen == 1) yield()
        k.partnerAus = true
        m.setzen(true)
        assertEquals("saved choice, refresh repeated", Quittungseinstellung(true, true, true), m.einstellung)
        sperre.complete(Unit)
        alte.join()
        assertEquals("outdated read is dropped", true, m.einstellung?.eigeneWahl)

        // The refresh ends while the save is still running.
        val schreibsperre = CompletableDeferred<Unit>()
        k.schreibsperre = schreibsperre
        val schreiben = launch { m.setzen(false) }
        while (!m.laeuft) yield()
        m.laden()
        assertEquals("read during the save is dropped", false, m.einstellung?.eigeneWahl)
        k.partnerAus = false
        schreibsperre.complete(Unit)
        schreiben.join()
        assertEquals(Quittungseinstellung(false, false, false), m.einstellung)
    }

    /** The error of a failed save stays through its repeated refresh, but never returns after a later save. */
    @Test
    fun quittungenJeChatAlterFehler() = begrenzt {
        val k = SignalKlient().apply { global = false }
        val m = Chatquittungen(k, "g")
        m.laden()
        val sperreAlt = CompletableDeferred<Unit>()
        k.chatLesesperre = sperreAlt
        val alte = launch { m.laden() }
        while (k.chatLesungen == 1) yield()

        // The failed save repeats the refresh, which is held back too.
        val sperreNeu = CompletableDeferred<Unit>()
        k.chatLesesperre = sperreNeu
        k.schreibFehler = true
        val erste = launch { m.setzen(true) }
        while (k.chatLesungen == 2) yield()
        assertNotNull(m.fehler)
        k.schreibFehler = false
        m.setzen(true)
        assertNull(m.fehler)
        sperreNeu.complete(Unit)
        sperreAlt.complete(Unit)
        erste.join()
        alte.join()
        assertNull("error of the earlier save", m.fehler)
        assertEquals(true, m.einstellung?.eigeneWahl)

        // Without a later save the error survives the repeated refresh.
        val sperre = CompletableDeferred<Unit>()
        k.chatLesesperre = sperre
        val lesen = launch { m.laden() }
        val vorher = k.chatLesungen
        while (k.chatLesungen == vorher) yield()
        k.schreibFehler = true
        m.setzen(false)
        sperre.complete(Unit)
        lesen.join()
        assertNotNull(m.fehler)
        assertEquals(true, m.einstellung?.eigeneWahl)
    }

    /** A failed first read shows an error instead of „on“; a value already read survives a failed reload. */
    @Test
    fun quittungenGlobal() = begrenzt {
        val k = SignalKlient().apply { global = false; quittungenKaputt = true }
        val m = SicherheitsEinstellungen(k)
        m.laden()
        assertTrue(m.geladen)
        assertNull(m.quittungen)
        assertNotNull(m.quittungenFehler)
        m.quittungenSetzen(true)
        assertFalse("unknown value cannot be switched", k.global)
        k.quittungenKaputt = false
        m.quittungenLaden()
        assertEquals(false, m.quittungen)
        assertNull(m.quittungenFehler)
        k.quittungenKaputt = true
        m.laden()
        assertEquals(false, m.quittungen)
        assertNull(m.quittungenFehler)
    }

    /** A second tap on „Erneut versuchen“ starts no second read; a slow read never undoes a newer choice. */
    @Test
    fun quittungenUeberlappend() = begrenzt {
        val k = SignalKlient().apply { global = false; lesesperre = CompletableDeferred() }
        val m = SicherheitsEinstellungen(k)
        val erste = launch { m.quittungenLaden() }
        while (k.lesungen == 0) yield()
        assertTrue(m.quittungenLaedt)
        val zweite = launch { m.quittungenLaden() }
        try {
            // The first read is still held back: the second call has to return on its own.
            assertNotNull("second call returns at once", withTimeoutOrNull(5_000) { zweite.join() })
            assertEquals(1, k.lesungen)
        } finally {
            k.lesesperre?.complete(Unit)
        }
        erste.join()
        assertFalse(m.quittungenLaedt)
        assertEquals(false, m.quittungen)

        k.lesesperre = CompletableDeferred()
        val alte = launch { m.quittungenLaden() }
        while (k.lesungen == 1) yield()
        m.quittungenSetzen(true)
        assertEquals(true, m.quittungen)
        k.lesesperre?.complete(Unit)
        alte.join()
        assertTrue(k.global)
        assertEquals("outdated read is dropped", true, m.quittungen)
    }

    /** AE-23: the tap on „Neue Nachricht“ reloads the open chat, and only while unlocked. */
    @Test
    fun mitteilungGetippt() = begrenzt {
        val a = AppModell(
            AppModell.Konfiguration(server = "http://127.0.0.1:9", onion = null, verzeichnis = Files.createTempDirectory("signale").toFile()),
            CoroutineScope(Dispatchers.Unconfined),
        )
        val k = SignalKlient()
        fun setzen(name: String, art: Class<*>, wert: Any) =
            AppModell::class.java.getDeclaredMethod(name, art).apply { isAccessible = true }.invoke(a, wert)
        setzen("setKlient", Klient::class.java, k)
        a.sicht.chatOffen("offen", "anna", false)
        a.mitteilungGetippt()
        assertTrue("locked: nothing", k.neuGeladen.isEmpty())
        setzen("setPhase", AppModell.Phase::class.java, AppModell.Phase.Offen)
        a.mitteilungGetippt()
        assertEquals(listOf("offen"), k.neuGeladen)
        assertEquals("offen", a.getipptGeladen)
        assertEquals("open chat: the others are fetched too", 1, k.abrufe)
        // FE-10: the chat list shows the fetch after a tap (background) and after unlocking (closed app).
        a.sicht.chatZu("offen")
        assertFalse(a.wirdAbgerufen)
        for (ausloesen in listOf<suspend () -> Unit>({ a.mitteilungGetippt() }, { a.entsperrt() })) {
            val sperre = kotlinx.coroutines.CompletableDeferred<Unit>().also { k.abrufsperre = it }
            ausloesen()
            assertTrue(a.wirdAbgerufen)
            sperre.complete(Unit)
            while (a.wirdAbgerufen) kotlinx.coroutines.delay(5)
        }
        assertEquals(3, k.abrufe)
    }
}
