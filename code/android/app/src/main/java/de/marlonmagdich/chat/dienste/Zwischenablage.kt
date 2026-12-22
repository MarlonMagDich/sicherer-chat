package de.marlonmagdich.chat.dienste

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle
import android.os.SystemClock

/**
 * Clipboard for secrets (D-35): marked sensitive (Android 13+ hides it in the clipboard preview
 * and keyboards' suggestions) and cleared after 60 seconds. If the process dies before that, the
 * next app start clears it. Accepted residual risk: other apps may read it within that window.
 */
object Zwischenablage {
    const val FRIST_MS = 60_000L
    /** Latest delay of the alarm after [FRIST_MS]. */
    const val FENSTER_MS = 5_000L
    private const val ETIKETT = "mmd. chat"
    private const val SPEICHER = "zwischenablage"
    private const val BIS = "loeschen_bis"
    private val faden = Handler(Looper.getMainLooper())

    fun geheimKopieren(c: Context, text: String) {
        val cm = c.getSystemService(ClipboardManager::class.java) ?: return
        val clip = ClipData.newPlainText(ETIKETT, text)
        clip.description.extras = PersistableBundle().apply {
            if (Build.VERSION.SDK_INT >= 33) {
                putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true)
            } else {
                putBoolean("android.content.extra.IS_SENSITIVE", true)
            }
        }
        cm.setPrimaryClip(clip)
        val bis = System.currentTimeMillis() + FRIST_MS
        c.getSharedPreferences(SPEICHER, Context.MODE_PRIVATE).edit().putLong(BIS, bis).apply()
        val app = c.applicationContext
        faden.removeCallbacksAndMessages(null)
        faden.postDelayed({ leeren(app) }, FRIST_MS)
        wecker(app, FRIST_MS)
    }

    /**
     * FE-06: the handler above does not run while Android freezes the app in the background
     * (the user switched apps to paste), so the clip outlived its 60 s. An alarm wakes the
     * process for [Leeren]; a window alarm needs no exact-alarm permission.
     */
    private fun wecker(c: Context, inMs: Long) {
        val am = c.getSystemService(AlarmManager::class.java) ?: return
        am.setWindow(AlarmManager.ELAPSED_REALTIME_WAKEUP, SystemClock.elapsedRealtime() + inMs, FENSTER_MS, absicht(c))
    }

    private fun absicht(c: Context): PendingIntent = PendingIntent.getBroadcast(
        c, 0, Intent(c, Leeren::class.java),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    /** Alarm target: clears the clip if it is still ours. */
    class Leeren : BroadcastReceiver() {
        override fun onReceive(c: Context, i: Intent?) = aufraeumen(c)
    }

    /** App start: clear a passphrase whose 60 s ran out while the app was gone. */
    fun aufraeumen(c: Context) {
        val bis = c.getSharedPreferences(SPEICHER, Context.MODE_PRIVATE).getLong(BIS, 0)
        if (bis == 0L) return
        val rest = bis - System.currentTimeMillis()
        if (rest <= 0) {
            leeren(c)
        } else {
            faden.postDelayed({ leeren(c.applicationContext) }, rest)
            wecker(c.applicationContext, rest)
        }
    }

    private fun leeren(c: Context) {
        c.getSharedPreferences(SPEICHER, Context.MODE_PRIVATE).edit().remove(BIS).apply()
        val cm = c.getSystemService(ClipboardManager::class.java) ?: return
        // In the background Android may hide the clip description: clear in that case too.
        val beschreibung = try {
            cm.primaryClipDescription
        } catch (_: Exception) {
            null
        }
        if (beschreibung == null || beschreibung.label == ETIKETT) {
            try {
                cm.clearPrimaryClip()
            } catch (_: Exception) {
            }
        }
    }
}
