package de.marlonmagdich.chat

import android.graphics.Bitmap
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextClearance
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

/**
 * Compose UI flow on an emulator (BA-24/T10): registration, contact by code, message and
 * one-time view against the local test server (debug build with CHAT_TESTSERVER, reached via
 * `adb reverse`) and the scripted partner „gegenstelle“. Instrumentation arguments:
 * `einladung` (invite for the app account) and `kontaktcode` (contact code of gegenstelle).
 */
@RunWith(AndroidJUnit4::class)
class AblaufTest {
    @get:Rule val regel = createEmptyComposeRule()

    private val argumente = InstrumentationRegistry.getArguments()
    private lateinit var szene: ActivityScenario<Hauptaktivitaet>
    private val kontext = InstrumentationRegistry.getInstrumentation().targetContext

    @Before
    fun starten() {
        assumeTrue("keine Testumgebung", BuildConfig.TESTSERVER.isNotEmpty() && argumente.getString("einladung") != null)
        // Fresh data: the app process already exists (instrumentation), the core is not open yet
        // only if nothing touched it; delete the store before the activity starts it.
        File(kontext.noBackupFilesDir, "chat").deleteRecursively()
        szene = ActivityScenario.launch(Hauptaktivitaet::class.java)
    }

    @After
    fun ende() {
        if (::szene.isInitialized) szene.close()
    }

    @Test
    fun registrierungNachrichtUndEinmal() {
        registrieren()
        kontaktPerCode()
        nachricht()
        einmal()
        mitteilungAntippen()
        torOhneSchalter()
    }

    /** BA-34/T10 (AE-23): the intent of „Neue Nachricht“ returns to the open chat with the new messages. */
    private fun mitteilungAntippen() {
        regel.onNodeWithTag("eingabe").performTextInput("Zweite vom Emulator")
        regel.onNodeWithTag("senden").performClick()
        wartenText("Zweite vom Emulator", 3_000)
        val app = (kontext.applicationContext as Anwendung).app
        assertNull(app.getipptGeladen)
        szene.onActivity { it.startActivity(Hauptaktivitaet.ausMitteilung(it)) }
        // Set only by the tap handler; the reply alone could come from a normal update.
        regel.waitUntil(60_000) { app.getipptGeladen != null }
        assertEquals(app.sicht.offenerChat, app.getipptGeladen)
        wartenText("Antwort: Zweite vom Emulator", 90_000)
        regel.onNodeWithTag("nachrichten").assertExists()
        regel.onNodeWithTag("eingabe").assertExists()
        bild("10b-mitteilung-angetippt")
        szene.onActivity {
            androidx.core.view.WindowCompat.getInsetsController(it.window, it.window.decorView)
                .hide(androidx.core.view.WindowInsetsCompat.Type.ime())
        }
        warten("reiter-einstellungen")
    }

    private fun warten(tag: String, ms: Long = 30_000) {
        regel.waitUntil(ms) { regel.onAllNodesWithTag(tag).fetchSemanticsNodes().isNotEmpty() }
    }

    private fun wartenText(text: String, ms: Long = 30_000) {
        regel.waitUntil(ms) { regel.onAllNodes(hasText(text, substring = true)).fetchSemanticsNodes().isNotEmpty() }
    }

    private fun knopf(tag: String): SemanticsNodeInteraction = regel.onNodeWithTag(tag).performScrollTo()

    private fun registrieren() {
        warten("willkommen", 60_000)
        bild("01-willkommen")
        knopf("konto-erstellen").performClick()
        knopf("benachrichtigen-nein").performClick()
        knopf("hinweise-weiter").performClick()
        regel.onNodeWithTag("einladung").performTextInput(argumente.getString("einladung")!!)
        val name = "android" + System.currentTimeMillis().toString().takeLast(6)
        regel.onNodeWithTag("benutzername").performTextInput(name)
        wartenText("Verfügbar.")
        val passphrase = regel.onNodeWithTag("passphrase").fetchSemanticsNode()
            .config.getOrNull(SemanticsProperties.ContentDescription)!!.first()
        bild("02-formular")
        knopf("verstanden").performClick()
        knopf("weiter").performClick()
        // Answers from the shown passphrase: words by position (number token excluded), the number.
        val teile = passphrase.split(" ")
        val zahlIndex = teile.indexOfFirst { t -> t.all { it.isDigit() } }
        val zahl = teile[zahlIndex]
        val woerter = teile.filterIndexed { i, _ -> i != zahlIndex }
        regel.onNodeWithTag("antwort-zahl").performTextInput(zahl)
        for (i in woerter.indices) {
            val knoten = regel.onAllNodesWithTag("antwort-$i").fetchSemanticsNodes()
            if (knoten.isNotEmpty()) regel.onNodeWithTag("antwort-$i").performTextInput(woerter[i])
        }
        bild("03-abfrage")
        knopf("erstellen").performClick()
        warten("einfuehrung-schritt", 90_000)
        bild("04-einfuehrung")
        repeat(3) { knopf("einfuehrung-weiter").performClick(); regel.waitForIdle() }
        warten("reiter-chats", 30_000)
        bild("05-chats-leer")
    }

    private fun kontaktPerCode() {
        regel.onNodeWithTag("reiter-kontakte").performClick()
        knopf("per-code").performClick()
        regel.onNodeWithTag("kontaktcode").performTextInput(argumente.getString("kontaktcode")!!)
        knopf("einloesen").performClick()
        wartenText("gegenstelle ist jetzt dein Kontakt.", 60_000)
        bild("06-kontakt")
    }

    private fun nachricht() {
        // The tab bar is hidden while the keyboard is open (Hauptansicht); close it as a user would.
        szene.onActivity {
            androidx.core.view.WindowCompat.getInsetsController(it.window, it.window.decorView)
                .hide(androidx.core.view.WindowInsetsCompat.Type.ime())
        }
        warten("reiter-chats")
        regel.onNodeWithTag("reiter-chats").performClick()
        regel.onNodeWithTag("reiter-chats").performClick() // back to the tab root
        wartenText("gegenstelle", 30_000)
        bild("07-chatliste")
        regel.onAllNodes(hasText("gegenstelle")).onFirst().performClick()
        warten("eingabe")
        regel.onNodeWithTag("eingabe").performTextInput("Hallo vom Emulator")
        regel.onNodeWithTag("senden").performClick()
        // Optimistic sending (AE-23): bubble at once, the field is free for the next message.
        regel.waitUntil(3_000) { regel.onAllNodes(hasText("Hallo vom Emulator") and hasTestTag("eingabe").not()).fetchSemanticsNodes().isNotEmpty() }
        regel.onNodeWithTag("eingabe").performTextInput("Los")
        regel.onNode(hasTestTag("eingabe") and hasText("Los")).assertExists()
        regel.onNodeWithTag("senden").assertIsEnabled()
        regel.onNodeWithTag("eingabe").performTextClearance()
        wartenText("Antwort: Hallo vom Emulator", 90_000)
        // The partner has read it: two ticks.
        regel.waitUntil(60_000) {
            regel.onAllNodesWithContentDescription("Gelesen", useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
        }
        // The reply can arrive (observer) before the send call has returned; wait for the clock to go.
        regel.waitUntil(60_000) {
            regel.onAllNodesWithContentDescription("Wird gesendet", useUnmergedTree = true).fetchSemanticsNodes().isEmpty()
        }
        bild("08-chat")
    }

    private fun einmal() {
        warten("einmal-oeffnen", 90_000)
        regel.onAllNodes(hasText("Einmal-Nachricht – antippen zum Öffnen", substring = true)).onFirst()
        check(regel.onAllNodes(hasText("Geheim von der Gegenstelle")).fetchSemanticsNodes().isEmpty())
        regel.onAllNodes(hasTestTag("einmal-oeffnen")).onFirst().performClick()
        warten("einmal-text", 30_000)
        regel.onNodeWithText("Geheim von der Gegenstelle", substring = true).assertExists()
        bild("09-einmal-offen")
        regel.onNodeWithTag("einmal-schliessen").performClick()
        wartenText("Einmal-Nachricht – geöffnet", 30_000)
        check(regel.onAllNodes(hasText("Geheim von der Gegenstelle")).fetchSemanticsNodes().isEmpty())
        bild("10-einmal-geschlossen")
    }

    /** D-34: Tor always on – the settings show the card without a switch; troubleshooting reachable. */
    private fun torOhneSchalter() {
        regel.onNodeWithTag("reiter-einstellungen").performClick()
        warten("tor")
        check(regel.onAllNodes(hasText("Über Tor verbinden")).fetchSemanticsNodes().isEmpty())
        knopf("verbindungsprobleme-oeffnen").performClick()
        warten("verbindungsprobleme")
        regel.onNodeWithTag("tor-erneut").assertExists()
        bild("11-verbindungsprobleme")
    }

    /** Screenshot into the app's external files (pulled by CI with adb). */
    private fun bild(name: String) {
        regel.waitForIdle()
        val ordner = File(kontext.getExternalFilesDir(null), "bilder").apply { mkdirs() }
        val b = regel.onRoot().captureToImage().asAndroidBitmap()
        File(ordner, "$name.png").outputStream().use { b.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }
}

private fun androidx.compose.ui.test.SemanticsNodeInteractionCollection.onFirst() = this[0]
