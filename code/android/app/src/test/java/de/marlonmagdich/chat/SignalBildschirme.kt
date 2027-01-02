package de.marlonmagdich.chat

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.layout.layout
import de.marlonmagdich.chat.ansichten.AmEndeBleiben
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.marlonmagdich.chat.ansichten.Ziel
import de.marlonmagdich.chat.ansichten.Navigation
import de.marlonmagdich.chat.ansichten.LokaleNavigation
import de.marlonmagdich.chat.ansichten.GruppeInfoAnsicht
import de.marlonmagdich.chat.ansichten.ChatAnsicht
import uniffi.klient.Systemart
import uniffi.klient.NachrichtAnsicht
import uniffi.klient.KlientFehler
import androidx.compose.ui.unit.Density
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Composable
import android.os.Looper
import android.provider.Settings
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasProgressBarRangeInfo
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeDown
import de.marlonmagdich.chat.ansichten.Blase
import de.marlonmagdich.chat.ansichten.Hauptansicht
import de.marlonmagdich.chat.ansichten.EntsperrenAnsicht
import de.marlonmagdich.chat.ansichten.QuittungKarte
import de.marlonmagdich.chat.ansichten.QuittungenGlobal
import de.marlonmagdich.chat.gestaltung.Blatt
import de.marlonmagdich.chat.gestaltung.Geruest
import de.marlonmagdich.chat.gestaltung.bewegungReduziert
import de.marlonmagdich.chat.logik.ChatModell
import de.marlonmagdich.chat.logik.Geruestart
import de.marlonmagdich.chat.logik.Quittungstexte
import de.marlonmagdich.chat.logik.SicherheitsEinstellungen
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import uniffi.klient.Chatart
import uniffi.klient.Klient
import uniffi.klient.Sendestatus
import uniffi.klient.TorPhase
import uniffi.klient.TorStatus

/** Ticks, skeletons, read-receipt card and the lock screen before Tor (BA-34/T09), without a server. */
class SignalBildschirme(geraet: String, qualifier: String, dunkel: Boolean) : BildschirmTest(geraet, qualifier, dunkel) {
    private val k = SignalKlient()

    /** Reduced motion: the static state, also what makes the pictures repeatable. */
    @Before
    fun ruhig() {
        Settings.Global.putFloat(RuntimeEnvironment.getApplication().contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 0f)
    }

    private fun da(tag: String) = regel.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().isNotEmpty()

    @Test
    fun haken() {
        val modell = ChatModell(k, "g")
        bild("haken") {
            Blatt {
                Blase(SignalKlient.nachricht("0", "Bist du schon da?", null), false, modell)
                Sendestatus.entries.forEach { Blase(SignalKlient.nachricht(it.name, "Nachricht $it", it), false, modell) }
            }
        }
        for (text in listOf("Wird gesendet", "Gesendet", "Gelesen", "Nicht gesendet")) {
            assertEquals(text, 1, regel.onAllNodes(hasContentDescription(text)).fetchSemanticsNodes().size)
        }
        regel.onNodeWithTag("erneut-senden").performClick()
        regel.waitForIdle()
        assertEquals(listOf(Sendestatus.FEHLER.name), k.erneut)
    }

    @Test
    fun gerueste() {
        bild("gerueste") {
            Blatt {
                Geruest(Geruestart.ZEILEN, anzahl = 2)
                Geruest(Geruestart.KARTEN, anzahl = 2)
                Geruest(Geruestart.BLASEN)
            }
        }
        assertEquals(3, regel.onAllNodes(hasContentDescription("Wird geladen")).fetchSemanticsNodes().size)
    }

    private fun textDa(text: String) = regel.onAllNodes(hasText(text, substring = true)).fetchSemanticsNodes().isNotEmpty()
    private fun lage(tag: String) = regel.onNodeWithTag(tag).fetchSemanticsNode().boundsInRoot

    /** BA-37: skeleton, preview loading, loaded: never two at once, and no row moves or changes height. */
    @Test
    fun chatlisteLaden() {
        val alt = listOf(
            SignalKlient.chat("Familie", "Bis morgen 👋🏽", 5uL, art = Chatart.GRUPPE),
            SignalKlient.chat("anna", "Eine längere Nachricht, die auf keinem Telefon in eine einzige Zeile passt, auch nicht quer", 4uL),
            SignalKlient.chat("ben 🎉", "Hallo", 3uL, 2u),
            SignalKlient.chat("mia", null, 2uL),
        )
        val sperre = CompletableDeferred<Unit>()
        SignalKlient.setzen(app, "setKlient", Klient::class.java, k)
        k.abrufsperre = sperre
        runBlocking { app.entsperrt() }
        bild("chatliste-geruest") { Hauptansicht(app) }
        assertTrue(da("geruest"))
        assertFalse(textDa("Noch keine Chats"))
        val geruest = lage("geruest")
        k.neueChats = alt
        sperre.complete(Unit)
        regel.waitUntil(5_000) { da("chat-mia") }
        assertFalse(da("geruest"))
        val zeilen = alt.map { "chat-${it.titel}" }
        val abstand = lage(zeilen[1]).top - lage(zeilen[0]).top
        assertEquals("skeleton as high as the four rows", geruest.height, 4 * abstand, 1f)
        assertEquals(geruest.top, lage(zeilen[0]).top, 0f)

        // Next opening: rows with loading message lines, then the texts; the second chat got a message.
        val offen = CompletableDeferred<Unit>()
        k.abrufsperre = offen
        k.neueChats = alt.map { if (it.titel == "anna") it.copy(ungelesen = 1u) else it }
        app.mitteilungGetippt()
        regel.waitForIdle()
        speichern("chatliste-vorschau-laedt")
        assertFalse(da("geruest"))
        assertFalse(textDa("Hallo"))
        assertTrue(textDa("ben 🎉"))
        assertEquals(4, regel.onAllNodes(hasContentDescription("Nachricht wird geladen")).fetchSemanticsNodes().size)
        val vorher = zeilen.map(::lage)
        offen.complete(Unit)
        regel.waitUntil(5_000) { textDa("Hallo") }
        speichern("chatliste-geladen")
        assertEquals(0, regel.onAllNodes(hasContentDescription("Nachricht wird geladen")).fetchSemanticsNodes().size)
        assertEquals(vorher, zeilen.map(::lage))
        vorher.zipWithNext { a, b -> assertEquals("equal row heights", abstand, b.top - a.top, 1f) }
    }

    /** BA-37: pull-to-refresh keeps the texts and shows its indicator; a full fetch shows the same one (FE-10). */
    @Test
    fun chatlisteZiehen() {
        k.chatzeilen = listOf(SignalKlient.chat("anna", "Hallo", 2uL), SignalKlient.chat("ben", "Bis morgen", 1uL))
        SignalKlient.setzen(app, "setKlient", Klient::class.java, k)
        runBlocking { app.entsperrt() }
        bild(null) { Hauptansicht(app) }
        fun indikator() = regel.onAllNodes(hasProgressBarRangeInfo(ProgressBarRangeInfo.Indeterminate)).fetchSemanticsNodes().size
        fun laedt() = regel.onAllNodes(hasContentDescription("Nachricht wird geladen")).fetchSemanticsNodes().size
        regel.waitUntil(5_000) { textDa("Hallo") && indikator() == 0 }

        val ziehen = CompletableDeferred<Unit>().also { k.abrufsperre = it }
        val vorher = k.abrufe
        regel.onNodeWithTag("chatliste").performTouchInput { swipeDown() }
        regel.waitUntil(5_000) { k.abrufe == vorher + 1 }
        regel.waitForIdle()
        assertFalse("not a full fetch", app.wirdAbgerufen)
        assertEquals("refresh indicator", 1, indikator())
        assertTrue(textDa("Hallo") && textDa("Bis morgen"))
        assertEquals(0, laedt())
        ziehen.complete(Unit)
        regel.waitUntil(5_000) { indikator() == 0 }

        val voll = CompletableDeferred<Unit>().also { k.abrufsperre = it }
        app.mitteilungGetippt()
        regel.waitUntil(5_000) { laedt() == 2 }
        assertEquals("FE-10 indicator", 1, indikator())
        assertFalse(textDa("Hallo"))
        voll.complete(Unit)
        regel.waitUntil(5_000) { textDa("Hallo") && indikator() == 0 }
    }

    /** The motion setting changes both ways while the screen stays composed. */
    @Test
    fun bewegungFolgtEinstellung() {
        val r = RuntimeEnvironment.getApplication().contentResolver
        var ruhig: Boolean? = null
        bild(null) { ruhig = bewegungReduziert() }
        assertEquals(true, ruhig)
        for ((skala, erwartet) in listOf(1f to false, 0f to true)) {
            Settings.Global.putFloat(r, Settings.Global.ANIMATOR_DURATION_SCALE, skala)
            r.notifyChange(Settings.Global.getUriFor(Settings.Global.ANIMATOR_DURATION_SCALE), null)
            shadowOf(Looper.getMainLooper()).idle()
            regel.waitForIdle()
            assertEquals(erwartet, ruhig)
        }
    }

    /** Unknown value: error and retry instead of a switch; the stored „off“ appears once it is read. */
    @Test
    fun quittungenNichtGeladen() {
        k.global = false
        k.quittungenKaputt = true
        val m = SicherheitsEinstellungen(k)
        runBlocking { m.laden() }
        bild("quittungen-fehler") { Blatt { QuittungenGlobal(m) } }
        assertFalse(da("lesebestaetigungen"))
        assertTrue(da("fehler"))
        k.quittungenKaputt = false
        regel.onNodeWithTag("lesebestaetigungen-laden").performClick()
        regel.waitForIdle()
        regel.onNodeWithTag("lesebestaetigungen").assertIsOff()
        assertFalse(da("fehler"))
    }

    @Test
    fun quittungKarte() {
        k.partnerAus = true
        bild("quittungen-kontakt") { Blatt { QuittungKarte(app, k, "g", gruppenchat = false) } }
        regel.onNodeWithTag("partner-aus").assertExists()
        regel.onNodeWithText(Quittungstexte.EINZELN).assertExists()
        regel.onNodeWithTag("chat-lesebestaetigungen").performClick()
        regel.onNodeWithText("Aus").performClick()
        regel.waitForIdle()
        assertEquals(false, k.wahl)
    }

    @Test
    fun quittungKarteGruppe() {
        bild("quittungen-gruppe") { Blatt { QuittungKarte(app, k, "g", gruppenchat = true) } }
        regel.onNodeWithText(Quittungstexte.GRUPPE).assertExists()
        assertFalse(da("partner-aus"))
    }

    /** AE-23: the scan starts by itself, before Tor; then „Entsperrt – Tor wird aufgebaut…“. */
    @Test
    fun entsperrenVorTor() {
        k.wege = listOf(SignalKlient.geraeteweg())
        app.meldenTor(TorStatus(TorPhase.STARTET, 30u, "Tor wird gestartet …", null, ""))
        bild(null) { EntsperrenAnsicht(app, k) }
        regel.waitUntil(5_000) { k.scans == 1 }
        assertTrue(da("gesperrt"))
        k.scan.complete(Unit)
        regel.waitUntil(5_000) { da("entsperrt-warte-auf-tor") }
        speichern("entsperrt-warte-auf-tor")
        regel.onNodeWithText("Entsperrt – Tor wird aufgebaut…").assertExists()
        assertTrue(app.wartetAufTor)
        assertFalse(da("gesperrt"))
        assertEquals("one prompt only", 1, k.scans)
    }

    /** Without biometrics no prompt; the passphrase can be used before Tor is ready. */
    @Test
    fun ohneBiometrieKeineAbfrage() {
        app.meldenTor(TorStatus(TorPhase.STARTET, 30u, "Tor wird gestartet …", null, ""))
        bild(null) { EntsperrenAnsicht(app, k) }
        assertEquals(0, k.scans)
        regel.onNodeWithTag("entsperren").assertIsNotEnabled()
        regel.onNodeWithTag("passphrase-eingabe").performTextInput("eins zwei")
        regel.onNodeWithTag("entsperren").assertIsEnabled()
    }

    private val ziele = mutableStateListOf<Ziel>()

    /** Chat „g“ with [nachrichten], as group „Runde“ or 1:1 with anna. */
    private fun chat(name: String?, gruppe: Boolean, nachrichten: List<NachrichtAnsicht>, schrift: Float = 1f, hoehe: Dp = Dp.Unspecified) {
        SignalKlient.setzen(app, "setKlient", Klient::class.java, k)
        k.chatzeilen = listOf(SignalKlient.chat("g", null, art = if (gruppe) Chatart.GRUPPE else Chatart.KONTAKT).copy(titel = if (gruppe) "Runde" else "anna"))
        k.gespeichert = nachrichten
        bild(name) { MitNavigation(schrift) { Box(Modifier.height(hoehe)) { ChatAnsicht(app, k, "g") } } }
    }

    @Composable
    private fun MitNavigation(schrift: Float, inhalt: @Composable () -> Unit) {
        val dichte = LocalDensity.current
        CompositionLocalProvider(
            LokaleNavigation provides Navigation(listOf(ziele), {}, { 0 }),
            LocalDensity provides Density(dichte.density, schrift),
        ) { inhalt() }
    }

    private fun tippen(vararg namen: String) {
        k.tippende = namen.toList()
        regel.runOnUiThread { app.meldenTippen("g") }
        regel.waitForIdle()
    }

    private fun ankommen(n: NachrichtAnsicht) {
        k.gespeichert = k.gespeichert + n
        regel.runOnUiThread { app.meldenChat("g") }
        regel.waitForIdle()
    }

    private val verlauf = (1..30).map { SignalKlient.nachricht("n$it", "Nachricht Nummer $it", null) }

    /** AE-27: at the end the bubble and the message come into view; the message takes the bubble's place. */
    @Test
    fun tippblaseAmEnde() {
        chat(null, false, verlauf)
        assertTrue("opening shows the end", textDa("Nummer 30"))
        assertFalse(da("tippblase"))
        tippen("anna")
        speichern("tippblase")
        assertEquals(1, regel.onAllNodes(hasContentDescription("anna tippt…")).fetchSemanticsNodes().size)
        assertTrue("header text stays", textDa("tippt…"))
        regel.onNodeWithTag("tippblase").assertIsDisplayed()
        tippen()
        assertFalse(da("tippblase"))
        tippen("anna")
        ankommen(SignalKlient.nachricht("n31", "Da ist sie", null))
        assertTrue(textDa("Da ist sie"))
        tippen()
        regel.onNodeWithText("Da ist sie").assertIsDisplayed()
    }

    /** AE-27: an empty chat in a low window (keyboard open) with a large font: the bubble is above the input. */
    @Test
    fun tippblaseImLeerenChat() {
        chat(null, false, emptyList(), schrift = 2f, hoehe = 430.dp)
        assertTrue(textDa("Noch keine Nachrichten"))
        tippen("anna")
        speichern("tippblase-leer")
        val blase = regel.onNodeWithTag("tippblase").assertIsDisplayed()
        // Unclipped: what the list cuts off counts too.
        val unten = blase.getUnclippedBoundsInRoot().bottom
        assertTrue("bubble ends at $unten", unten <= regel.onNodeWithTag("nachrichten").getUnclippedBoundsInRoot().bottom)
        ankommen(SignalKlient.nachricht("n1", "Da ist sie", null))
        tippen()
        regel.onNodeWithText("Da ist sie").assertIsDisplayed()
    }

    /** AE-27 with motion on: the dots move; the message takes the bubble's place without a jump back. */
    @Test
    fun tippblaseBewegt() {
        Settings.Global.putFloat(RuntimeEnvironment.getApplication().contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f)
        chat(null, false, verlauf)
        val uhr = regel.mainClock
        // By hand: with the automatic clock the test rule stops endless animations.
        uhr.autoAdvance = false
        fun signal(vararg namen: String) {
            k.tippende = namen.toList()
            regel.runOnUiThread { app.meldenTippen("g") }
        }
        fun frames(n: Int, nach: () -> Unit = {}) = repeat(n) { uhr.advanceTimeByFrame(); regel.waitForIdle(); nach() }
        signal("anna")
        frames(90)
        val blase = regel.onNodeWithTag("tippblase").assertIsDisplayed()
        val bilder = (1..6).map {
            frames(12)
            val b = blase.captureToImage().asAndroidBitmap()
            IntArray(b.width * b.height).also { p -> b.getPixels(p, 0, b.width, 0, 0, b.width, b.height) }.toList()
        }
        assertTrue("dots move", bilder.toSet().size >= 4)

        fun ort() = regel.onNodeWithText("Nachricht Nummer 30").getUnclippedBoundsInRoot().top
        val ende = blase.getUnclippedBoundsInRoot().bottom
        val orte = mutableListOf(ort())
        // As in the core: the signal ends just before the message is there.
        signal()
        frames(3) { orte += ort() }
        k.gespeichert = k.gespeichert + SignalKlient.nachricht("n31", "Da ist sie", null)
        regel.runOnUiThread { app.meldenChat("g") }
        frames(60) { orte += ort() }
        assertTrue(textDa("Da ist sie"))
        assertFalse(da("tippblase"))
        for ((a, b) in orte.zipWithNext()) assertTrue("no jump back: $orte", b <= a + 1.dp)
        val neu = regel.onNodeWithText("Da ist sie").assertIsDisplayed().getUnclippedBoundsInRoot().bottom
        assertTrue("$neu is not below $ende", neu <= ende + 1.dp)
    }

    /** AE-27: reading further up, neither bubble nor message moves the history; an own message does. */
    @Test
    fun obenLesenBleibt() {
        chat(null, false, verlauf)
        regel.onNodeWithTag("nachrichten").performTouchInput { swipeDown() }
        regel.waitForIdle()
        assertFalse(textDa("Nummer 30"))
        val sichtbar = (1..30).first { textDa("Nummer $it") }
        fun ort() = regel.onNodeWithText("Nachricht Nummer $sichtbar").fetchSemanticsNode().boundsInRoot
        val vorher = ort()
        tippen("anna")
        assertEquals("typing signal", listOf("anna"), app.tippende["g"])
        assertEquals("after the typing signal", vorher, ort())
        ankommen(SignalKlient.nachricht("n31", "Da ist sie", null))
        assertEquals("after the message", vorher, ort())
        tippen()
        assertEquals("after the end of typing", vorher, ort())
        assertFalse("the new message is further down", textDa("Da ist sie"))
        k.freigabe.trySend(Unit)
        regel.onNodeWithTag("eingabe").performTextInput("Meine Antwort")
        regel.onNodeWithTag("senden").performClick()
        regel.waitUntil(5_000) { textDa("Meine Antwort") && !textDa("Nummer $sichtbar") }
        regel.onNodeWithText("Meine Antwort").assertIsDisplayed()
    }

    /** BA-41/R: the move to the end may be decided while a layout pass runs; it must not force another one. */
    @Test
    fun endeWaehrendLayout() {
        k.gespeichert = verlauf
        val modell = ChatModell(k, "g")
        val liste = LazyListState()
        var anstoss by mutableStateOf(false)
        var imLayout = 0
        regel.setContent {
            LaunchedEffect(modell) { modell.abholen() }
            Box(
                Modifier.layout { inhalt, grenzen ->
                    if (anstoss && imLayout++ == 0) {
                        modell.ende.gesendet()
                        Snapshot.sendApplyNotifications()
                    }
                    val p = inhalt.measure(grenzen)
                    layout(p.width, p.height) { p.place(0, 0) }
                },
            ) {
                LazyColumn(Modifier.height(300.dp), state = liste) { items(60) { Box(Modifier.height(40.dp)) } }
                AmEndeBleiben(liste, modell) { false }
            }
        }
        regel.waitUntil(5_000) { !liste.canScrollForward }
        regel.runOnIdle { runBlocking { liste.scrollToItem(0) }; modell.ende.gescrollt(1_000, 48) }
        regel.waitForIdle()
        assertTrue("reading further up", liste.canScrollForward)
        regel.runOnIdle { anstoss = true }
        regel.waitForIdle()
        assertTrue("decided during layout", imLayout > 0)
        assertFalse("at the end again", liste.canScrollForward)
    }

    private val gruppenverlauf = listOf(
        SignalKlient.systemzeile("s1", "ben hat dich hinzugefügt", Systemart.GRUPPE),
        SignalKlient.von("neu", "1", "Hallo zusammen"),
        SignalKlient.systemzeile("s2", "ein-sehr-langer-benutzername hat noch-ein-langer-benutzername, mia und udo hinzugefügt", Systemart.GRUPPE),
        SignalKlient.von("blockiert", "2", "Hi"),
        SignalKlient.systemzeile("s3", "kim hat die Gruppe verlassen", Systemart.GRUPPE),
        SignalKlient.systemzeile("s4", "mia hat einen Screenshot gemacht", Systemart.BILDSCHIRMFOTO),
    )

    /** AE-27, AE-29: group lines and one bubble for two people, also with a large font. */
    @Test
    fun gruppenchat() {
        k.mitglieder = SignalKlient.alleStaende
        k.tippende = listOf("jonas", "mia")
        chat(null, true, gruppenverlauf)
        tippen("jonas", "mia")
        speichern("gruppenchat")
        assertEquals(4, regel.onAllNodes(hasTestTag("systemzeile")).fetchSemanticsNodes().size)
        assertEquals(1, regel.onAllNodes(hasTestTag("tippblase")).fetchSemanticsNodes().size)
        assertEquals(1, regel.onAllNodes(hasContentDescription("jonas und mia tippen…")).fetchSemanticsNodes().size)
        // Only the sender that can be added is tappable, not the blocked one.
        assertEquals(1, regel.onAllNodes(hasTestTag("absender")).fetchSemanticsNodes().size)
        regel.onNodeWithTag("absender").performClick()
        regel.waitForIdle()
        regel.onNodeWithTag("mitglied-aktion").assertTextContains("Als Kontakt hinzufügen").performClick()
        regel.waitForIdle()
        assertEquals(listOf("anfragen g neu"), k.kontaktAufrufe)
        regel.onNodeWithTag("mitglied-aktion").assertTextContains("Angefragt").assertIsNotEnabled()
    }

    /** AE-28: every member state at the sender name; the list has the same in [mitgliederAlsKontakte]. */
    @Test
    fun absenderAlsKontakte() {
        k.mitglieder = SignalKlient.alleStaende
        val namen = listOf("neu", "offen", "fragt", "kontakt", "blockiert", "doppelt")
        chat(null, true, namen.map { SignalKlient.von(it, "n-$it", "Text von $it") })
        val erwartet = mapOf("neu" to "Als Kontakt hinzufügen", "offen" to "Angefragt", "fragt" to "Anfrage annehmen", "kontakt" to "Chat öffnen")
        fun name(n: String) = hasTestTag("absender") and (hasText(n) or hasAnyDescendant(hasText(n)))
        for (n in namen) {
            regel.onNodeWithTag("nachrichten").performScrollToNode(hasText("Text von $n") or hasAnyDescendant(hasText("Text von $n")))
            regel.waitForIdle()
            val text = erwartet[n]
            assertEquals(n, if (text == null) 0 else 1, regel.onAllNodes(name(n)).fetchSemanticsNodes().size)
            if (text == null) continue
            regel.onNode(name(n)).performClick()
            regel.waitForIdle()
            regel.onNodeWithTag("mitglied-aktion").assertTextContains(text)
            regel.onNodeWithText("Schließen").performClick()
            regel.waitForIdle()
            assertFalse(da("mitglied-dialog"))
        }
        assertEquals(emptyList<String>(), k.kontaktAufrufe)
    }

    @Test
    fun gruppenchatGrosseSchrift() {
        k.mitglieder = SignalKlient.alleStaende
        chat(null, true, gruppenverlauf, schrift = 2f)
        tippen("jonas", "mia")
        speichern("gruppenchat-gross")
        regel.onNodeWithTag("tippblase").assertIsDisplayed()
    }

    /** AE-28: member list and dialog with a large font. */
    @Test
    fun mitgliederGrosseSchrift() {
        k.mitglieder = SignalKlient.alleStaende
        k.admin = true
        bild("mitglieder-gross") { MitNavigation(2f) { GruppeInfoAnsicht(app, k, "g") } }
        regel.onNodeWithTag("mitglied-neu").performScrollTo()
        speichern("mitglieder-gross-liste")
        regel.onNodeWithTag("mitglied-neu").performClick()
        regel.waitForIdle()
        regel.onNodeWithTag("mitglied-aktion").assertIsDisplayed().assertTextContains("Als Kontakt hinzufügen")
        speichern("mitglied-gross", dialog = true)
    }

    /** AE-28: the member list offers what each state allows; admin actions stay. */
    @Test
    fun mitgliederAlsKontakte() {
        k.mitglieder = SignalKlient.alleStaende
        k.admin = true
        bild(null) { MitNavigation(1f) { GruppeInfoAnsicht(app, k, "g") } }
        for (name in listOf("ich", "blockiert", "doppelt")) assertFalse(name, da("mitglied-$name"))
        val erwartet = mapOf("neu" to "Als Kontakt hinzufügen", "offen" to "Angefragt", "fragt" to "Anfrage annehmen", "kontakt" to "Chat öffnen")
        for ((name, text) in erwartet) {
            regel.onNodeWithTag("mitglied-$name").performScrollTo().performClick()
            regel.waitForIdle()
            regel.onNodeWithTag("mitglied-aktion").assertTextContains(text)
            speichern("mitglied-$name", dialog = true)
            if (name != "kontakt") regel.onNodeWithText("Schließen").performClick()
            regel.waitForIdle()
        }
        speichern("mitglieder")
        regel.onNodeWithTag("mitglied-aktion").performClick()
        regel.waitForIdle()
        assertEquals(listOf<Ziel>(Ziel.Chat("chat-kontakt")), ziele.toList())
        assertFalse(da("mitglied-dialog"))
        assertEquals(6, regel.onAllNodes(hasText("Ändern")).fetchSemanticsNodes().size)

        k.kontaktFehler = KlientFehler.Eingabe("Achtung: Der Server nennt für neu andere Schlüssel als die Gruppe. Die Anfrage wurde nicht gesendet.")
        regel.onNodeWithTag("mitglied-neu").performScrollTo().performClick()
        regel.waitForIdle()
        regel.onNodeWithTag("mitglied-aktion").performClick()
        regel.waitForIdle()
        regel.onNodeWithText("Warnung").assertIsDisplayed()
        speichern("mitglied-warnung", dialog = true)
    }
}
