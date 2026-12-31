package de.marlonmagdich.chat

import uniffi.klient.KlientFehler
import de.marlonmagdich.chat.logik.MitgliedModell
import de.marlonmagdich.chat.logik.Mitgliedsaktion
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.ChatModell
import de.marlonmagdich.chat.logik.Chatquittungen
import de.marlonmagdich.chat.logik.Entsperren
import de.marlonmagdich.chat.logik.Listenanzeige
import de.marlonmagdich.chat.logik.Pulsieren
import de.marlonmagdich.chat.logik.Quittungstexte
import de.marlonmagdich.chat.logik.Sendeanzeige
import de.marlonmagdich.chat.logik.SicherheitsEinstellungen
import de.marlonmagdich.chat.logik.Texte
import de.marlonmagdich.chat.logik.Verlaufsende
import de.marlonmagdich.chat.logik.Tippdrossel
import de.marlonmagdich.chat.logik.Tipppunkte
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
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
import uniffi.klient.Ausgangsende
import uniffi.klient.Klient
import uniffi.klient.Quittungseinstellung
import uniffi.klient.Sendestatus
import java.nio.file.Files
import uniffi.klient.TorPhase
import uniffi.klient.TorStatus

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
    fun verlaufsende() {
        val e = Verlaufsende()
        assertTrue("opening goes to the end", e.nachziehen(900))
        assertFalse("already there", e.nachziehen(0))
        e.gescrollt(400, Verlaufsende.SPIEL)
        assertFalse("reading further up", e.nachziehen(900))
        e.gesendet()
        assertTrue("own message", e.nachziehen(900))
        e.gescrollt(400, Verlaufsende.SPIEL)
        e.gescrollt(Verlaufsende.SPIEL, Verlaufsende.SPIEL)
        assertTrue("back at the end", e.nachziehen(1))
    }

    @Test
    fun tipppunkte() {
        assertEquals(0f, Tipppunkte.hoehe(0f, 0), 0.001f)
        assertEquals(1f, Tipppunkte.hoehe(0.25f, 0), 0.001f)
        assertEquals("rests for half the round", 0f, Tipppunkte.hoehe(0.75f, 0), 0.001f)
        assertEquals("the second follows", 1f, Tipppunkte.hoehe(0.41f, 1), 0.001f)
        assertTrue(Tipppunkte.hoehe(0.1f, 0) > Tipppunkte.hoehe(0.1f, 1))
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
        SignalKlient.setzen(a, "setKlient", Klient::class.java, k)
        a.sicht.chatOffen("offen", "anna", false)
        a.mitteilungGetippt()
        assertTrue("locked: nothing", k.neuGeladen.isEmpty())
        SignalKlient.setzen(a, "setPhase", AppModell.Phase::class.java, AppModell.Phase.Offen)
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

    private fun appMit(k: SignalKlient, bereich: CoroutineScope = CoroutineScope(Dispatchers.Unconfined)) = AppModell(
        AppModell.Konfiguration(server = "http://127.0.0.1:9", onion = null, verzeichnis = Files.createTempDirectory("signale").toFile()),
        bereich,
    ).also { SignalKlient.setzen(it, "setKlient", Klient::class.java, k) }

    /** FE-13: the job joins the running end of the app; later runs try again; without a core only the note counts. */
    @Test
    fun ausgangImHintergrund() = begrenzt {
        val k = SignalKlient().apply {
            ausgangsperre = CompletableDeferred()
            ausgangsende = Ausgangsende.SPAETER
        }
        val a = appMit(k)
        val ende = async(Dispatchers.Unconfined) { a.hintergrund() }
        val job = async(Dispatchers.Unconfined) { a.ausgangNachholen() }
        assertFalse(ende.isCompleted || job.isCompleted)
        k.ausgangsperre!!.complete(Unit)
        assertEquals(Ausgangsende.SPAETER, ende.await())
        assertEquals(Ausgangsende.SPAETER, job.await())
        assertEquals("joined, no second attempt", 0, k.nachgeholt)
        k.ausgangsende = Ausgangsende.FERTIG
        assertEquals(Ausgangsende.FERTIG, a.ausgangNachholen())
        assertEquals(1, k.nachgeholt)
    }

    /** BA-37: stored chats stand there while the fetch still runs; the new text comes only after it, also after a failed one. */
    @Test
    fun chatlisteBeimOeffnen() = begrenzt {
        val alt = listOf(SignalKlient.chat("anna", "alt", 2uL), SignalKlient.chat("ben", "alt", 1uL))
        for (fehler in listOf(false, true)) {
            val k = SignalKlient().apply {
                chatzeilen = alt
                stummgeschaltet = listOf("ben")
                neueChats = listOf(alt[0], SignalKlient.chat("ben", "neu", 3uL, 1u))
                abrufFehler = fehler
            }
            val a = appMit(k)
            for (ausloesen in listOf<suspend () -> Unit>({ a.entsperrt() }, { a.mitteilungGetippt() })) {
                k.chatzeilen = alt
                a.chatliste!!.laden()
                val sperre = CompletableDeferred<Unit>().also { k.abrufsperre = it }
                ausloesen()
                val l = a.chatliste!!
                assertTrue("message lines load", a.wirdAbgerufen)
                assertEquals(Listenanzeige.ZEILEN, l.anzeige(a.wirdAbgerufen))
                assertEquals(listOf("anna", "ben"), l.chats.map { it.titel })
                assertEquals(setOf("ben"), l.stumm)
                // What the list shows the moment the loading ends.
                sperre.complete(Unit)
                while (a.wirdAbgerufen) yield()
                assertEquals(if (fehler) listOf("anna", "ben") else listOf("ben", "anna"), l.chats.map { it.titel })
                assertEquals(if (fehler) "alt" else "neu", l.chats.first { it.titel == "ben" }.letzte?.text)
                assertNull(l.fehler)
            }
        }
    }

    /** BA-37: nothing stored: skeleton until the fetch is done, then the chats or the empty card. */
    @Test
    fun chatlisteOhneChats() = begrenzt {
        for (neu in listOf(emptyList(), listOf(SignalKlient.chat("anna", "neu")))) {
            val k = SignalKlient().apply { neueChats = neu }
            val a = appMit(k)
            assertEquals("nothing read yet", Listenanzeige.GERUEST, a.chatliste!!.anzeige(false))
            val sperre = CompletableDeferred<Unit>().also { k.abrufsperre = it }
            a.entsperrt()
            assertTrue(a.chatliste!!.geladen)
            assertEquals(Listenanzeige.GERUEST, a.chatliste!!.anzeige(a.wirdAbgerufen))
            sperre.complete(Unit)
            while (a.wirdAbgerufen) yield()
            assertEquals(if (neu.isEmpty()) Listenanzeige.LEER else Listenanzeige.ZEILEN, a.chatliste!!.anzeige(a.wirdAbgerufen))
        }
    }

    /** BA-37: locking discards titles and previews, also when a fetch still running reads them again. */
    @Test
    fun chatlisteNachSperre() = begrenzt {
        val k = SignalKlient().apply { chatzeilen = listOf(SignalKlient.chat("anna", "geheim")) }
        val a = appMit(k)
        val sperre = CompletableDeferred<Unit>().also { k.abrufsperre = it }
        a.entsperrt()
        assertEquals(1, a.chatliste!!.chats.size)
        a.meldenGesperrt()
        assertEquals(AppModell.Phase.Gesperrt, a.phase)
        assertTrue(a.chatliste!!.chats.isEmpty())
        sperre.complete(Unit)
        while (a.wirdAbgerufen) yield()
        assertTrue(a.chatliste!!.chats.isEmpty())
        assertFalse(a.chatliste!!.geladen)
    }

    /** BA-37: a lock or reset during the first read of an unlock wins: no fetch, the app stays closed. */
    @Test
    fun sperreBeimErstenLesen() = begrenzt {
        for (vorher in listOf(AppModell.Phase.Gesperrt, AppModell.Phase.Registrieren)) for (reset in listOf(false, true)) {
            val k = SignalKlient().apply { chatzeilen = listOf(SignalKlient.chat("anna", "geheim")) }
            val a = appMit(k)
            SignalKlient.setzen(a, "setPhase", AppModell.Phase::class.java, vorher)
            val sperre = CompletableDeferred<Unit>().also { k.listensperre = it }
            val oeffnen = launch(Dispatchers.Unconfined) { a.entsperrt() }
            assertTrue("held in the first read", oeffnen.isActive)
            val stand = a.sperrStand
            if (reset) a.zurueckgesetzt("weg") else a.meldenGesperrt()
            sperre.complete(Unit)
            oeffnen.join()
            assertEquals(if (reset) AppModell.Phase.Willkommen else AppModell.Phase.Gesperrt, a.phase)
            if (!reset) assertEquals("fresh lock screen", stand + 1, a.sperrStand)
            assertEquals("no fetch", 0, k.abrufe)
            assertFalse(a.wirdAbgerufen)
            assertTrue(a.chatliste!!.chats.isEmpty())
            // The next unlock works.
            if (!reset) {
                a.entsperrt()
                assertEquals(AppModell.Phase.Offen, a.phase)
                assertEquals(1, k.abrufe)
            }
            if (reset) a.klient?.close()
        }
    }

    /** BA-37: locked between „Tor is up“ and the start of the unlock that waited for it. */
    @Test
    fun sperreNachTor() = begrenzt {
        for (gesperrt in listOf(true, false)) {
            val k = SignalKlient()
            val a = appMit(k, this)
            SignalKlient.setzen(a, "setPhase", AppModell.Phase::class.java, AppModell.Phase.Gesperrt)
            a.meldenTor(TorStatus(TorPhase.STARTET, 30u, "…", null, ""))
            a.geoeffnet()
            a.meldenTor(TorStatus(TorPhase.BEREIT, 100u, "…", null, ""))
            if (gesperrt) a.meldenGesperrt()
            repeat(20) { yield() }
            assertEquals(if (gesperrt) AppModell.Phase.Gesperrt else AppModell.Phase.Offen, a.phase)
            assertEquals(if (gesperrt) 0 else 1, k.abrufe)
        }
    }

    /** AE-28: every member state, the calls behind it, no second request while one runs, warning on another key. */
    @Test
    fun mitgliedAlsKontakt() = begrenzt {
        assertEquals(
            listOf(null, "Als Kontakt hinzufügen", "Angefragt", "Anfrage annehmen", "Chat öffnen", null, null),
            SignalKlient.alleStaende.map { Mitgliedsaktion.von(it.stand)?.text },
        )
        val k = SignalKlient().apply { mitglieder = SignalKlient.alleStaende }
        val m = MitgliedModell(k, "g", "neu").apply { laden() }
        k.kontaktFehler = KlientFehler.Eingabe("Achtung: Der Server nennt für neu andere Schlüssel als die Gruppe.")
        assertNull(m.ausfuehren())
        assertTrue(m.warnung)
        assertEquals(Mitgliedsaktion.HINZUFUEGEN, m.aktion)
        k.kontaktFehler = KlientFehler.Netzwerk("Keine Verbindung.")
        m.ausfuehren()
        assertEquals("Keine Verbindung.", m.fehler)
        assertFalse(m.warnung)

        k.kontaktFehler = null
        k.kontaktAufrufe.clear()
        k.kontaktsperre = CompletableDeferred()
        val erste = launch { m.ausfuehren() }
        while (k.kontaktAufrufe.isEmpty()) yield()
        m.ausfuehren()
        k.kontaktsperre?.complete(Unit)
        erste.join()
        assertEquals(listOf("anfragen g neu"), k.kontaktAufrufe)
        assertEquals("Anfrage an neu gesendet.", m.meldung)
        assertNull(m.fehler)
        assertEquals(Mitgliedsaktion.ANGEFRAGT, m.aktion)
        m.ausfuehren()
        assertEquals("„Angefragt“ sends nothing", 1, k.kontaktAufrufe.size)

        // A second dialog opened while the first one's request is under way, also from another group.
        k.mitglieder = SignalKlient.alleStaende
        k.kontaktAufrufe.clear()
        k.kontaktsperre = CompletableDeferred()
        val alt = MitgliedModell(k, "g", "neu").apply { laden() }
        val lauf = launch { alt.ausfuehren() }
        while (k.kontaktAufrufe.isEmpty()) yield()
        val neu = MitgliedModell(k, "h", "neu").apply { laden() }
        assertTrue("runs in every dialog", neu.laeuft)
        neu.ausfuehren()
        k.kontaktsperre?.complete(Unit)
        lauf.join()
        assertFalse(neu.laeuft)
        assertEquals("not reloaded yet", Mitgliedsaktion.HINZUFUEGEN, neu.aktion)
        neu.ausfuehren()
        assertEquals("one request in all", listOf("anfragen g neu"), k.kontaktAufrufe)
        assertEquals(Mitgliedsaktion.ANGEFRAGT, neu.aktion)

        val f = MitgliedModell(k, "g", "fragt").apply { laden() }
        assertNull(f.ausfuehren())
        assertEquals("annehmen anfrage-fragt", k.kontaktAufrufe.last())
        assertEquals("fragt ist jetzt dein Kontakt.", f.meldung)
        assertEquals("chat-fragt", f.ausfuehren())
    }
}
