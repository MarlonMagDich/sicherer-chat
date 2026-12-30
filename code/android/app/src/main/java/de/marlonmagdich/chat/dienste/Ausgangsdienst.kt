package de.marlonmagdich.chat.dienste

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.os.Build
import androidx.core.app.NotificationManagerCompat
import de.marlonmagdich.chat.Anwendung
import de.marlonmagdich.chat.logik.Benachrichtigungen
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import uniffi.klient.Ausgangsende

/**
 * FE-13: messages sent right before closing the app still go out. The core does the work
 * (`hintergrund`); this job only keeps Android from freezing or killing the process meanwhile and
 * runs again later, once there is a network, if something was left.
 */
class Ausgangsdienst : JobService() {
    private val bereich = MainScope()
    private var lauf: Job? = null

    override fun onStartJob(p: JobParameters): Boolean {
        val app = (application as? Anwendung)?.app ?: return false
        lauf = bereich.launch {
            val ende = app.ausgangNachholen()
            // Finished first: planning the next attempt replaces the job of the same id.
            jobFinished(p, false)
            auswerten(this@Ausgangsdienst, ende)
        }
        return true
    }

    /** Android ends the job early: once more later. */
    override fun onStopJob(p: JobParameters): Boolean {
        lauf?.cancel()
        return true
    }

    override fun onDestroy() {
        bereich.cancel()
        super.onDestroy()
    }

    companion object {
        internal const val JOB = 13
        internal const val MITTEILUNG = 2
        internal const val TEXT = "Eine Nachricht wurde noch nicht gesendet. Öffne mmd. chat."
        private const val PAUSE_MS = 60_000L

        /** App just went to the background: runs at once, also offline (the time limit must end). */
        fun festhalten(c: Context) = planen(c) {
            if (Build.VERSION.SDK_INT >= 31) setExpedited(true) else setMinimumLatency(0)
        }

        private fun spaeter(c: Context) = planen(c) {
            setMinimumLatency(PAUSE_MS).setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
        }

        private fun planen(c: Context, art: JobInfo.Builder.() -> Unit) {
            val job = JobInfo.Builder(JOB, ComponentName(c, Ausgangsdienst::class.java)).apply(art).build()
            c.getSystemService(JobScheduler::class.java)?.schedule(job)
        }

        fun auswerten(c: Context, ende: Ausgangsende) {
            when (ende) {
                Ausgangsende.FERTIG -> {}
                Ausgangsende.SPAETER -> spaeter(c)
                Ausgangsende.MELDEN ->
                    if (Benachrichtigungen.an) Pushdienst.mitteilen(c, MITTEILUNG, TEXT, wiederholt = true)
            }
        }

        /** App in the foreground again: it sends by itself. */
        fun beenden(c: Context) {
            c.getSystemService(JobScheduler::class.java)?.cancel(JOB)
            NotificationManagerCompat.from(c).cancel(MITTEILUNG)
        }
    }
}
