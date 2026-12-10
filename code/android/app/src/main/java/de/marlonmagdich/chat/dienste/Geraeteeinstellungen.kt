package de.marlonmagdich.chat.dienste

import android.app.Activity
import android.content.Context
import android.os.Build
import android.view.WindowManager
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/**
 * Settings that belong to this device only (not synced through the core): screen protection
 * (BA-25 T01). Stored in private SharedPreferences; app backup is off (manifest), so they never
 * leave the device. Observable for Compose.
 */
object Geraeteeinstellungen {
    private const val SPEICHER = "geraet"
    private const val BILDSCHIRMSCHUTZ = "bildschirmschutz"

    /** „Bildschirmschutz“: FLAG_SECURE on the whole window (default on). */
    var bildschirmschutz by mutableStateOf(true)
        private set

    private var geladen = false

    fun laden(c: Context) {
        if (geladen) return
        val p = c.getSharedPreferences(SPEICHER, Context.MODE_PRIVATE)
        bildschirmschutz = p.getBoolean(BILDSCHIRMSCHUTZ, true)
        geladen = true
    }

    fun bildschirmschutzSetzen(c: Context, an: Boolean) {
        bildschirmschutz = an
        c.getSharedPreferences(SPEICHER, Context.MODE_PRIVATE).edit().putBoolean(BILDSCHIRMSCHUTZ, an).apply()
    }

    /**
     * Applies screen protection to the activity window. With protection on, FLAG_SECURE blocks
     * screenshots, screen recordings and casting and blanks the app-switcher preview. The preview
     * stays empty on Android 13+ even with protection off (`setRecentsScreenshotEnabled(false)`).
     */
    fun anwenden(a: Activity) {
        if (bildschirmschutz) {
            a.window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        } else {
            a.window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) a.setRecentsScreenshotEnabled(false)
    }
}
