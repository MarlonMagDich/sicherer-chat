package de.marlonmagdich.chat

import android.os.Looper
import android.provider.Settings
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import de.marlonmagdich.chat.ansichten.Blase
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
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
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
