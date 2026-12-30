package de.marlonmagdich.chat

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import de.marlonmagdich.chat.dienste.Pushdienst
import de.marlonmagdich.chat.logik.Benachrichtigungen
import org.robolectric.Shadows
import de.marlonmagdich.chat.logik.Benachrichtigungston
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

/** BA-30: notification preferences (defaults, persistence) and the channel/sound mapping. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = android.app.Application::class)
class BenachrichtigungenTest {
    private val c get() = RuntimeEnvironment.getApplication()

    @Before
    fun vorbereiten() = Benachrichtigungen.zuruecksetzen(c)

    @After
    fun aufraeumen() = Benachrichtigungen.zuruecksetzen(c)

    @Test
    fun standardwerte() {
        assertTrue(Benachrichtigungen.an)
        assertEquals(Benachrichtigungston.EIGEN, Benachrichtigungen.ton)
        assertTrue(Benachrichtigungen.vibration)
        assertEquals("nachrichten_eigen_v1", Benachrichtigungen.kanal())
    }

    @Test
    fun bleibtGespeichert() {
        Benachrichtigungen.anSetzen(c, false)
        Benachrichtigungen.tonSetzen(c, Benachrichtigungston.AUS)
        Benachrichtigungen.vibrationSetzen(c, false)
        Benachrichtigungen.laden(c)
        assertFalse(Benachrichtigungen.an)
        assertEquals(Benachrichtigungston.AUS, Benachrichtigungen.ton)
        assertFalse(Benachrichtigungen.vibration)
        assertEquals("nachrichten_aus_v0", Benachrichtigungen.kanal())
    }

    @Test
    fun texte() {
        assertEquals(listOf("Eigener Ton", "Standardton", "Kein Ton"), Benachrichtigungston.entries.map { it.text })
    }

    @Test
    fun kanaeleUndKlang() {
        assertEquals("nachrichten_standard_v0", Benachrichtigungen.kanal(Benachrichtigungston.STANDARD, false))
        assertEquals("nachrichten_aus_v1", Benachrichtigungen.kanal(Benachrichtigungston.AUS, true))
        // All six combinations have distinct ids.
        val alle = Benachrichtigungston.entries.flatMap { t -> listOf(true, false).map { Benachrichtigungen.kanal(t, it) } }
        assertEquals(6, alle.toSet().size)
        assertEquals(
            Benachrichtigungen.Klang.Datei("android.resource://de.beispiel/raw/benachrichtigung"),
            Benachrichtigungen.klang("de.beispiel", Benachrichtigungston.EIGEN),
        )
        assertEquals(Benachrichtigungen.Klang.Standard, Benachrichtigungen.klang("de.beispiel", Benachrichtigungston.STANDARD))
        assertEquals(Benachrichtigungen.Klang.Stumm, Benachrichtigungen.klang("de.beispiel", Benachrichtigungston.AUS))
        // The legacy channel and other combinations go; foreign channels stay.
        assertEquals(
            listOf("nachrichten", "nachrichten_standard_v1"),
            Benachrichtigungen.veraltet(listOf("nachrichten", "nachrichten_standard_v1", "nachrichten_eigen_v1", "anderes"), "nachrichten_eigen_v1"),
        )
    }

    @Test
    fun kanalWechsel() {
        Shadows.shadowOf(c).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        val nm = c.getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel("nachrichten", "Nachrichten", NotificationManager.IMPORTANCE_HIGH))
        Pushdienst.zeigen(c)
        assertEquals(listOf("nachrichten_eigen_v1"), nm.notificationChannels.map { it.id })
        val eigen = nm.getNotificationChannel("nachrichten_eigen_v1")
        assertEquals("android.resource://${c.packageName}/raw/benachrichtigung", eigen.sound.toString())
        assertTrue(eigen.shouldVibrate())
        assertEquals(Notification.VISIBILITY_PUBLIC, eigen.lockscreenVisibility)

        Benachrichtigungen.tonSetzen(c, Benachrichtigungston.AUS)
        Benachrichtigungen.vibrationSetzen(c, false)
        Pushdienst.zeigen(c)
        assertEquals(listOf("nachrichten_aus_v0"), nm.notificationChannels.map { it.id })
        val still = nm.getNotificationChannel("nachrichten_aus_v0")
        assertEquals(null, still.sound)
        assertFalse(still.shouldVibrate())
        val n = Shadows.shadowOf(nm).allNotifications.last()
        assertEquals("Neue Nachricht", n.extras.getString(Notification.EXTRA_TEXT))
    }

    /** FE-14: closed or locked app: shown before the fetch, however long that takes. App open: the core decides. */
    @Test
    fun mitteilungVorDemAbholen() = runBlocking {
        Shadows.shadowOf(c).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        val nm = Shadows.shadowOf(c.getSystemService(NotificationManager::class.java))
        var beimAbholen = -1
        Pushdienst.empfangen(c, offenImBild = false) { beimAbholen = nm.size(); false }
        assertEquals("there before the fetch", 1, beimAbholen)
        assertEquals(1, nm.size())
        c.getSystemService(NotificationManager::class.java).cancelAll()

        Pushdienst.empfangen(c, offenImBild = true) { beimAbholen = nm.size(); false }
        assertEquals(0, beimAbholen)
        assertEquals("nothing new", 0, nm.size())
        Pushdienst.empfangen(c, offenImBild = true) { true }
        assertEquals(1, nm.size())
    }

    @Test
    fun eigenerTonVorhanden() {
        val id = c.resources.getIdentifier(Benachrichtigungen.EIGENER_TON, "raw", c.packageName)
        assertTrue(id != 0)
    }
}
