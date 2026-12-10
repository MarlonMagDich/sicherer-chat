package de.marlonmagdich.chat

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import de.marlonmagdich.chat.ansichten.EntsperrEinstellungen
import de.marlonmagdich.chat.ansichten.EntsperrenAnsicht
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.Entsperrwege
import kotlinx.coroutines.runBlocking
import org.junit.Test

/** Unlock screen and unlock settings (T05) against the local test server. */
class EntsperrenBildschirme(geraet: String, qualifier: String, dunkel: Boolean) : BildschirmTest(geraet, qualifier, dunkel) {

    @Test
    fun entsperrenMitPassphrase() {
        val passphrase = konto()
        runBlocking { app.sperren() }
        val k = app.klient!!
        bild("entsperren") { EntsperrenAnsicht(app, k) }
        regel.onNodeWithTag("gesperrt").assertIsDisplayed()
        regel.onNodeWithTag("entsperren").assertIsNotEnabled()
        regel.onNodeWithTag("passphrase-eingabe").performTextInput("falsch falsch")
        regel.onNodeWithTag("entsperren").performScrollTo().assertIsEnabled().performClick()
        regel.waitUntil(20_000) { regel.onAllNodes(androidx.compose.ui.test.hasTestTag("fehler")).fetchSemanticsNodes().isNotEmpty() }
        speichern("entsperren-fehler")
        regel.onNodeWithTag("passphrase-eingabe").performTextInput(passphrase)
        regel.onNodeWithTag("entsperren").performScrollTo().performClick()
        regel.waitUntil(60_000) { app.phase == AppModell.Phase.Offen || app.phase == AppModell.Phase.Einfuehrung }
    }

    @Test
    fun einstellungen() {
        konto()
        val k = app.klient!!
        bild("entsperren-einstellungen") { EntsperrEinstellungen(Entsperrwege(k)) }
    }
}
