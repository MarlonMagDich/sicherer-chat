package de.marlonmagdich.chat

import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import de.marlonmagdich.chat.ansichten.Einfuehrung
import de.marlonmagdich.chat.ansichten.KoppelnAnsicht
import de.marlonmagdich.chat.ansichten.RegistrierenAnsicht
import de.marlonmagdich.chat.ansichten.TorStartAnsicht
import de.marlonmagdich.chat.ansichten.VerbindungsproblemeAnsicht
import de.marlonmagdich.chat.ansichten.Willkommen
import de.marlonmagdich.chat.ansichten.Wurzel
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.Koppeln
import de.marlonmagdich.chat.logik.Registrierung
import org.junit.Test

/** Onboarding screens (T04). */
class StartBildschirme(geraet: String, qualifier: String, dunkel: Boolean) : BildschirmTest(geraet, qualifier, dunkel) {

    @Test
    fun willkommen() {
        bild("willkommen") { Willkommen(app) }
        regel.onNodeWithTag("willkommen").assertIsDisplayed()
    }

    @Test
    fun registrieren() {
        val k = app.klient!!
        lateinit var r: Registrierung
        bild("registrieren-1-frage") {
            r = Registrierung(k, rememberCoroutineScope())
            RegistrierenAnsicht(app, r)
        }
        regel.onNodeWithTag("benachrichtigen-nein").performScrollTo().performClick()
        speichern("registrieren-2-hinweise")
        regel.onNodeWithTag("hinweise-weiter").performScrollTo().performClick()
        regel.onNodeWithTag("einladung").performTextInput("abcd-efgh")
        speichern("registrieren-3-formular")
        regel.onNodeWithTag("passphrase-kopieren").performScrollTo().performClick()
        regel.onNodeWithTag("passphrase-kopiert").performScrollTo().assertIsDisplayed()
        speichern("registrieren-4-kopiert")
    }

    @Test
    fun einfuehrung() {
        bild("einfuehrung") { Einfuehrung(app) }
        regel.onNodeWithTag("einfuehrung-weiter").performScrollTo().performClick()
        speichern("einfuehrung-2")
    }

    @Test
    fun koppeln() {
        val k = app.klient!!
        bild("koppeln") { KoppelnAnsicht(app, Koppeln(k, rememberCoroutineScope())) }
    }

    @Test
    fun torStart() {
        bild("tor-start") { TorStartAnsicht(app) }
    }

    @Test
    fun verbindungsprobleme() {
        bild("verbindungsprobleme") { VerbindungsproblemeAnsicht(app) {} }
        regel.onNodeWithText("Erneut versuchen", substring = true).assertIsDisplayed()
    }

    @Test
    fun wurzelZeigtWillkommen() {
        bild("wurzel") { Wurzel(app) }
        check(app.phase == AppModell.Phase.Willkommen)
        regel.onNodeWithTag("willkommen").assertIsDisplayed()
    }
}
