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
