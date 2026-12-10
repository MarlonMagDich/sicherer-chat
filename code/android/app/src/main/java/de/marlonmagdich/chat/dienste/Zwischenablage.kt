package de.marlonmagdich.chat.dienste

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle

/**
 * Clipboard for secrets (D-35): marked sensitive (Android 13+ hides it in the clipboard preview
 * and keyboards' suggestions) and cleared after 60 seconds. If the process dies before that, the
 * next app start clears it. Accepted residual risk: other apps may read it within that window.
 */
object Zwischenablage {
    const val FRIST_MS = 60_000L
    private const val ETIKETT = "Sicherer Chat"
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
    }

    /** App start: clear a passphrase whose 60 s ran out while the app was gone. */
    fun aufraeumen(c: Context) {
        val bis = c.getSharedPreferences(SPEICHER, Context.MODE_PRIVATE).getLong(BIS, 0)
        if (bis == 0L) return
        val rest = bis - System.currentTimeMillis()
        if (rest <= 0) leeren(c) else faden.postDelayed({ leeren(c.applicationContext) }, rest)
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
