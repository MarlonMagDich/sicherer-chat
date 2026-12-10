package de.marlonmagdich.chat

import android.view.WindowManager
import androidx.activity.ComponentActivity
import de.marlonmagdich.chat.dienste.Geraeteeinstellungen
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

/** BA-25 T01: screen protection is on by default and sets/clears FLAG_SECURE. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = android.app.Application::class)
class SchutzTest {
    private fun sicher(a: ComponentActivity) =
        (a.window.attributes.flags and WindowManager.LayoutParams.FLAG_SECURE) != 0

    @Test
    fun bildschirmschutzStandardAnUndUmschaltbar() {
        val c = RuntimeEnvironment.getApplication()
        c.getSharedPreferences("geraet", 0).edit().clear().commit()
        Geraeteeinstellungen.laden(c)
        Geraeteeinstellungen.bildschirmschutzSetzen(c, c.getSharedPreferences("geraet", 0).getBoolean("bildschirmschutz", true))
        assertTrue(Geraeteeinstellungen.bildschirmschutz)

        val a = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()
        Geraeteeinstellungen.anwenden(a)
        assertTrue(sicher(a))

        Geraeteeinstellungen.bildschirmschutzSetzen(c, false)
        Geraeteeinstellungen.anwenden(a)
        assertFalse(sicher(a))
        assertEquals(false, c.getSharedPreferences("geraet", 0).getBoolean("bildschirmschutz", true))

        Geraeteeinstellungen.bildschirmschutzSetzen(c, true)
        Geraeteeinstellungen.anwenden(a)
        assertTrue(sicher(a))
    }
}

/** BA-25 T02: every input without personalised learning, passwords without suggestions. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = android.app.Application::class)
class TastaturTest {
    @Test
    fun keinLernenUndPasswortOhneVorschlaege() {
        val text = android.view.inputmethod.EditorInfo().apply {
            inputType = android.text.InputType.TYPE_CLASS_TEXT or android.text.InputType.TYPE_TEXT_FLAG_AUTO_CORRECT
        }
        de.marlonmagdich.chat.gestaltung.tastaturHaerten(text)
        assertTrue(text.imeOptions and android.view.inputmethod.EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING != 0)
        assertTrue(text.inputType and android.text.InputType.TYPE_TEXT_FLAG_AUTO_CORRECT != 0)

        val pw = android.view.inputmethod.EditorInfo().apply {
            inputType = android.text.InputType.TYPE_CLASS_TEXT or android.text.InputType.TYPE_TEXT_VARIATION_PASSWORD or
                android.text.InputType.TYPE_TEXT_FLAG_AUTO_CORRECT
        }
        de.marlonmagdich.chat.gestaltung.tastaturHaerten(pw)
        assertTrue(pw.imeOptions and android.view.inputmethod.EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING != 0)
        assertTrue(pw.inputType and android.text.InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS != 0)
        assertFalse(pw.inputType and android.text.InputType.TYPE_TEXT_FLAG_AUTO_CORRECT != 0)
    }
}

/** BA-25 T03: no backup, no cleartext. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = android.app.Application::class)
class ManifestTest {
    @Test
    fun keinBackupKeinKlartext() {
        val c = RuntimeEnvironment.getApplication()
        val info = c.packageManager.getApplicationInfo(c.packageName, 0)
        assertEquals(0, info.flags and android.content.pm.ApplicationInfo.FLAG_ALLOW_BACKUP)
        // Robolectric does not apply network security configs: read the resource itself.
        val xml = c.resources.getXml(R.xml.netzwerksicherheit)
        var klartext: String? = null
        while (xml.next() != org.xmlpull.v1.XmlPullParser.END_DOCUMENT) {
            if (xml.eventType == org.xmlpull.v1.XmlPullParser.START_TAG && xml.name == "base-config") {
                klartext = xml.getAttributeValue("http://schemas.android.com/apk/res/android", "cleartextTrafficPermitted")
                    ?: xml.getAttributeValue(null, "cleartextTrafficPermitted")
            }
        }
        assertEquals("false", klartext)
    }
}
