package de.marlonmagdich.chat

import android.Manifest
import android.app.Notification
import android.app.NotificationManager
import android.app.job.JobInfo
import android.app.job.JobScheduler
import de.marlonmagdich.chat.dienste.Ausgangsdienst
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows
import org.robolectric.annotation.Config
import uniffi.klient.Ausgangsende

/** FE-13: the job that lets the core finish the outbox, its retry and the content-free notification. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = android.app.Application::class)
class AusgangsdienstTest {
    private val c get() = RuntimeEnvironment.getApplication()
    private val jobs get() = c.getSystemService(JobScheduler::class.java)
    private val nm get() = c.getSystemService(NotificationManager::class.java)

    @Test
    fun laeuftSofortAuchOhneNetz() {
        Ausgangsdienst.festhalten(c)
        val job = jobs.getPendingJob(Ausgangsdienst.JOB)!!
        assertTrue(job.isExpedited)
        assertNull("the time limit ends offline too", job.requiredNetwork)
    }

    @Test
    fun spaeterErstMitNetz() {
        Ausgangsdienst.festhalten(c)
        Ausgangsdienst.auswerten(c, Ausgangsende.SPAETER)
        val job = jobs.allPendingJobs.single()
        assertEquals(JobInfo.NETWORK_TYPE_ANY, @Suppress("DEPRECATION") job.networkType)
        assertTrue(job.minLatencyMillis > 0)
        assertEquals(0, Shadows.shadowOf(nm).size())
        Ausgangsdienst.beenden(c)
        assertTrue(jobs.allPendingJobs.isEmpty())
    }

    @Test
    fun meldetOhneInhalt() {
        Shadows.shadowOf(c).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        Ausgangsdienst.auswerten(c, Ausgangsende.FERTIG)
        assertEquals(0, Shadows.shadowOf(nm).size())
        Ausgangsdienst.auswerten(c, Ausgangsende.MELDEN)
        val n = Shadows.shadowOf(nm).getNotification(Ausgangsdienst.MITTEILUNG)
        assertEquals("Eine Nachricht wurde noch nicht gesendet. Öffne mmd. chat.", n.extras.getString(Notification.EXTRA_TEXT))
        assertTrue(jobs.allPendingJobs.isEmpty())
        Ausgangsdienst.beenden(c)
        assertEquals(0, Shadows.shadowOf(nm).size())
    }
}
