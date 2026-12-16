package de.marlonmagdich.chat

import android.graphics.Bitmap
import android.os.ParcelFileDescriptor
import android.view.WindowManager
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import de.marlonmagdich.chat.dienste.Geraeteeinstellungen
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

/**
 * BA-25 review „No screenshot possible with protection on“ on a real Android system (emulator):
 * with „Bildschirmschutz“ on the window carries FLAG_SECURE and a system screenshot shows the app
 * area as one flat colour (blanked by the compositor); with it off the same screen is visible.
 */
@RunWith(AndroidJUnit4::class)
class BildschirmschutzTest {
    private val instrumentierung = InstrumentationRegistry.getInstrumentation()
    private val kontext = instrumentierung.targetContext

    @After
    fun zuruecksetzen() = Geraeteeinstellungen.bildschirmschutzSetzen(kontext, true)

    @Test
    fun schutzAnVerhindertBildschirmfoto() {
        val (flagge, farben) = aufnehmen(schutz = true)
        assertTrue("FLAG_SECURE fehlt", flagge)
        assertEquals("App-Bereich im Bildschirmfoto sichtbar", 1, farben)
    }

    @Test
    fun schutzAusZeigtInhalt() {
        val (flagge, farben) = aufnehmen(schutz = false)
        assertFalse("FLAG_SECURE trotz Schutz aus", flagge)
        assertTrue("Bildschirmfoto ohne Inhalt, Vergleich wertlos", farben > 1)
    }

    /** Starts the app with the setting, returns (FLAG_SECURE set, distinct colours in the app area). */
    private fun aufnehmen(schutz: Boolean): Pair<Boolean, Int> {
        Geraeteeinstellungen.bildschirmschutzSetzen(kontext, schutz)
        ActivityScenario.launch(Hauptaktivitaet::class.java).use { szene ->
            var flagge = false
            szene.onActivity {
                flagge = it.window.attributes.flags and WindowManager.LayoutParams.FLAG_SECURE != 0
            }
            // Let the first screen render, then capture the whole display as the system would.
            instrumentierung.waitForIdleSync()
            systemdialogeSchliessen()
            Thread.sleep(3_000)
            val bild = instrumentierung.uiAutomation.takeScreenshot() ?: error("kein Bildschirmfoto")
            val farben = farbenImAppBereich(bild)
            // Evidence for CI (android-tests artifact, same directory as the flow screenshots).
            val ordner = File(kontext.getExternalFilesDir(null), "bilder").apply { mkdirs() }
            File(ordner, "schutz-${if (schutz) "an" else "aus"}-$farben.png").outputStream()
                .use { bild.compress(Bitmap.CompressFormat.PNG, 100, it) }
            return flagge to farben
        }
    }

    /**
     * Closes system dialogs that were open before `hide_error_dialogs` took effect („Pixel Launcher isn't
     * responding“ on a slow emulator): they are drawn over the blanked app area and are no app content.
     */
    private fun systemdialogeSchliessen() {
        for (befehl in listOf(
            "am force-stop com.google.android.apps.nexuslauncher",
            "am broadcast -a android.intent.action.CLOSE_SYSTEM_DIALOGS",
        )) {
            // Reading to the end waits for the command.
            ParcelFileDescriptor.AutoCloseInputStream(instrumentierung.uiAutomation.executeShellCommand(befehl))
                .use { it.readBytes() }
        }
    }

    /** Distinct colours between the system bars (middle 80 % of the height), sampled every 4 px. */
    private fun farbenImAppBereich(b: Bitmap): Int {
        val farben = HashSet<Int>()
        for (y in b.height / 10 until b.height * 9 / 10 step 4) {
            for (x in 0 until b.width step 4) farben.add(b.getPixel(x, y))
        }
        return farben.size
    }
}
