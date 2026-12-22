package de.marlonmagdich.chat

import android.Manifest
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import de.marlonmagdich.chat.ansichten.BenachrichtigungenAnsicht
import de.marlonmagdich.chat.ansichten.LokaleNavigation
import de.marlonmagdich.chat.ansichten.Navigation
import de.marlonmagdich.chat.ansichten.Ziel
import de.marlonmagdich.chat.logik.Benachrichtigungen
import de.marlonmagdich.chat.logik.Benachrichtigungston
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows

/** BA-30 „Benachrichtigungen“ screen without a server; also rendered on a 390×844 dp phone. */
class BenachrichtigungenBildschirme(private val geraet: String, qualifier: String, dunkel: Boolean) : BildschirmTest(geraet, qualifier, dunkel) {
    private val c get() = RuntimeEnvironment.getApplication()

    @Before
    fun benachrichtigungenVorbereiten() = Benachrichtigungen.zuruecksetzen(c)

    @After
    fun benachrichtigungenZuruecksetzen() = Benachrichtigungen.zuruecksetzen(c)

    private fun ansicht(name: String) = bild(name) {
        val nav = Navigation(listOf(mutableStateListOf<Ziel>(Ziel.Benachrichtigungen)), {}, { 0 })
        CompositionLocalProvider(LokaleNavigation provides nav) { BenachrichtigungenAnsicht(app) }
    }

    private fun da(tag: String) = regel.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().isNotEmpty()

    @Test
    fun einstellungen() {
        Shadows.shadowOf(c).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        ansicht("benachrichtigungen")
        assertFalse(da("benachrichtigungen-blockiert"))
        regel.onNodeWithText("Eigener Ton ▾").assertIsDisplayed()

        regel.onNodeWithTag("benachrichtigungen-ton").performClick()
        regel.waitForIdle()
        regel.onNodeWithText("Standardton").performClick()
        regel.waitForIdle()
        assertEquals(Benachrichtigungston.STANDARD, Benachrichtigungen.ton)

        regel.onNodeWithTag("benachrichtigungen-vibration").assertIsOn().performClick().assertIsOff()
        assertFalse(Benachrichtigungen.vibration)

        regel.onNodeWithTag("benachrichtigungen-an").assertIsOn().performClick()
        regel.waitForIdle()
        regel.onNodeWithTag("benachrichtigungen-an").assertIsOff()
        assertFalse(Benachrichtigungen.an)
        assertFalse(da("benachrichtigungen-ton"))
        assertTrue(regel.onAllNodes(hasText(Benachrichtigungen.AUS_TEXT)).fetchSemanticsNodes().isNotEmpty())
        speichern("benachrichtigungen-aus")

        regel.onNodeWithTag("benachrichtigungen-an").performClick()
        regel.waitForIdle()
        assertTrue(Benachrichtigungen.an)
    }

    @Test
    fun blockiert() {
        Shadows.shadowOf(c).denyPermissions(Manifest.permission.POST_NOTIFICATIONS)
        ansicht("benachrichtigungen-blockiert")
        assertTrue(da("benachrichtigungen-blockiert"))
        assertTrue(da("android-einstellungen"))
    }

    /** Google gave no push token (BA-25/T05): honest hint, gone once a token arrives. */
    @Test
    fun ohneGoogle() {
        Shadows.shadowOf(c).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        app.pushFehler = true
        ansicht("benachrichtigungen-ohne-google")
        assertTrue(da("benachrichtigungen-ohne-google"))
        kotlinx.coroutines.runBlocking { app.pushTokenErhalten("t") }
        regel.waitForIdle()
        assertFalse(da("benachrichtigungen-ohne-google"))
    }

    /** FE-05: a failed server registration is shown instead of failing silently. */
    @Test
    fun anmeldungFehlt() {
        Shadows.shadowOf(c).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        app.pushAnmeldungFehlt = true
        ansicht("benachrichtigungen-anmeldung-fehlt")
        assertTrue(da("benachrichtigungen-anmeldung-fehlt"))
        app.pushAnmeldungFehlt = false
        regel.waitForIdle()
        assertFalse(da("benachrichtigungen-anmeldung-fehlt"))
    }

    /** The phone size of the acceptance check (390×844 dp), dark and light. */
    @Test
    fun telefon390() {
        org.junit.Assume.assumeTrue(geraet == "klein" || geraet == "klein-hell")
        RuntimeEnvironment.setQualifiers("w390dp-h844dp-xxhdpi")
        Shadows.shadowOf(c).denyPermissions(Manifest.permission.POST_NOTIFICATIONS)
        ansicht("benachrichtigungen-390x844")
        assertTrue(da("benachrichtigungen-blockiert"))
    }
}
