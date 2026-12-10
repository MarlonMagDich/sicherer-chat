package de.marlonmagdich.chat

import androidx.compose.foundation.layout.Column
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import de.marlonmagdich.chat.ansichten.BildschirmschutzKarte
import de.marlonmagdich.chat.ansichten.UnsicherGesperrt
import de.marlonmagdich.chat.ansichten.UnsicherKarte
import de.marlonmagdich.chat.dienste.Geraeteeinstellungen
import de.marlonmagdich.chat.dienste.UnsicheresGeraet
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.robolectric.RuntimeEnvironment

/** BA-25 T01/T04 screens without a server: screen protection, root warning card, refused unlock. */
class SchutzBildschirme(geraet: String, qualifier: String, dunkel: Boolean) : BildschirmTest(geraet, qualifier, dunkel) {
    private val c get() = RuntimeEnvironment.getApplication()

    @After
    fun zuruecksetzen() {
        Geraeteeinstellungen.unsicherSetzen(c, UnsicheresGeraet.WARNEN)
        Geraeteeinstellungen.bildschirmschutzSetzen(c, true)
        Geraeteeinstellungen.zuruecksetzen()
    }

    @Test
    fun schutzKarten() {
        Geraeteeinstellungen.zuruecksetzen(verdacht = true)
        bild("schutz-karten") { Column { BildschirmschutzKarte(); UnsicherKarte() } }
        regel.onNodeWithTag("geraet-verdacht").assertIsDisplayed()
        regel.onNodeWithTag("bildschirmschutz").assertIsOn().performClick().assertIsOff()
        assertFalse(Geraeteeinstellungen.bildschirmschutz)
        regel.onNodeWithTag("unsicher-sperren").assertIsOff().performClick().assertIsOn()
        assertEquals(UnsicheresGeraet.SPERREN, Geraeteeinstellungen.unsicher)
        assertTrue(Geraeteeinstellungen.entsperrenGesperrt)
        assertFalse(Geraeteeinstellungen.warnungZeigen)
        speichern("schutz-karten-aus")
    }

    @Test
    fun unsicherGesperrt() {
        Geraeteeinstellungen.zuruecksetzen(verdacht = true)
        Geraeteeinstellungen.unsicherSetzen(c, UnsicheresGeraet.SPERREN)
        bild("unsicher-gesperrt") { UnsicherGesperrt(app) }
        regel.onNodeWithTag("unsicher-gesperrt").assertIsDisplayed()
    }
}
