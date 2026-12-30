package de.marlonmagdich.chat

import android.os.Looper
import android.provider.Settings
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasProgressBarRangeInfo
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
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
}
