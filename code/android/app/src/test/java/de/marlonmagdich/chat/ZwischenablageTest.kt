package de.marlonmagdich.chat

import android.app.AlarmManager
import android.content.ClipboardManager
import android.content.Intent
import android.os.SystemClock
import de.marlonmagdich.chat.dienste.Zwischenablage
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows
import org.robolectric.annotation.Config

/** FE-06: a copied secret is cleared by an alarm, not only by an in-process timer. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = android.app.Application::class)
class ZwischenablageTest {
    private val c get() = RuntimeEnvironment.getApplication()

    @Test
    fun weckerLeertNachFrist() {
        val cm = c.getSystemService(ClipboardManager::class.java)
        Zwischenablage.geheimKopieren(c, "geheime passphrase")
        assertTrue(cm.hasPrimaryClip())

        val am = Shadows.shadowOf(c.getSystemService(AlarmManager::class.java))
        val wecker = am.peekNextScheduledAlarm()
        assertNotNull("alarm scheduled", wecker)
        val abstand = wecker!!.triggerAtTime - SystemClock.elapsedRealtime()
        assertTrue("fires after about 60 s, was $abstand", abstand in 59_000L..Zwischenablage.FRIST_MS)
        assertEquals(AlarmManager.ELAPSED_REALTIME_WAKEUP, wecker.type)

        // The frozen process does not run its handler; time passes, the alarm fires.
        Shadows.shadowOf(android.os.Looper.getMainLooper()).pause()
        SystemClock.setCurrentTimeMillis(System.currentTimeMillis() + Zwischenablage.FRIST_MS + 1)
        c.getSharedPreferences("zwischenablage", 0).edit().putLong("loeschen_bis", 1L).commit()
        Zwischenablage.Leeren().onReceive(c, Intent())
        assertFalse("clip cleared by the alarm", cm.hasPrimaryClip() && cm.primaryClip?.getItemAt(0)?.text == "geheime passphrase")
    }
}
