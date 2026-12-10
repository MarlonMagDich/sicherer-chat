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
 * (BA-25 T01) and the policy for rooted devices (T04). Stored in private SharedPreferences; app backup is off (manifest), so they never
 * leave the device. Observable for Compose.
 */
object Geraeteeinstellungen {
    private const val SPEICHER = "geraet"
    private const val BILDSCHIRMSCHUTZ = "bildschirmschutz"
    private const val UNSICHER = "unsicher"

    /** „Bildschirmschutz“: FLAG_SECURE on the whole window (default on). */
    var bildschirmschutz by mutableStateOf(true)
        private set

    /** What happens on a device with signs of root. Default: warn. */
    var unsicher by mutableStateOf(UnsicheresGeraet.WARNEN)
        private set

    /** Result of the root checks at app start ([Geraetepruefung]). */
    var verdacht by mutableStateOf(false)
        private set

    /** The start warning was confirmed in this launch. */
    var warnungBestaetigt by mutableStateOf(false)

    private var geladen = false

    /** `pruefen = false` for test builds against a local server (emulators look rooted). */
    fun laden(c: Context, pruefen: Boolean = true) {
        if (geladen) return
        val p = c.getSharedPreferences(SPEICHER, Context.MODE_PRIVATE)
        bildschirmschutz = p.getBoolean(BILDSCHIRMSCHUTZ, true)
        unsicher = UnsicheresGeraet.entries.firstOrNull { it.name == p.getString(UNSICHER, null) } ?: UnsicheresGeraet.WARNEN
        verdacht = pruefen && Geraetepruefung.verdacht(c)
        geladen = true
    }

    fun unsicherSetzen(c: Context, wert: UnsicheresGeraet) {
        unsicher = wert
        c.getSharedPreferences(SPEICHER, Context.MODE_PRIVATE).edit().putString(UNSICHER, wert.name).apply()
    }

    /** Unlocking is refused: suspicious device and the user chose „nicht entsperren“. */
    val entsperrenGesperrt: Boolean get() = verdacht && unsicher == UnsicheresGeraet.SPERREN

    /** Show the start warning (once per launch, only when unlocking is still allowed). */
    val warnungZeigen: Boolean get() = verdacht && unsicher == UnsicheresGeraet.WARNEN && !warnungBestaetigt

    /** For tests only. */
    internal fun zuruecksetzen(verdacht: Boolean = false) {
        geladen = false
        this.verdacht = verdacht
        warnungBestaetigt = false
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

/** Policy for devices with signs of root (BA-25 T04). */
enum class UnsicheresGeraet { WARNEN, SPERREN }

/** Honest texts of the root warning. A clean check proves nothing. */
object Geraetewarnung {
    const val TITEL = "Unsicheres Gerät"
    const val GRUNDSATZ = "Auf gerooteten oder veränderten Geräten kann die Verschlüsselung umgangen werden."
    const val BEFUND = "Sicherer Chat hat Hinweise darauf gefunden, dass dieses Gerät gerootet oder verändert ist. Andere Apps könnten dann deine Nachrichten und Schlüssel mitlesen."
    const val OHNE_BEFUND = "Sicherer Chat hat keine Hinweise auf Root gefunden. Eine Garantie ist das nicht: Gut versteckter Root-Zugriff bleibt unentdeckt."
    const val PRUEFUNG = "Zusätzlich lässt der Server dieses Gerät bei der Registrierung und beim Koppeln von Google Play Integrity prüfen. Das Ergebnis sehen deine Kontakte als Gerätestufe."
    const val EINSTELLUNG = "Auf unsicheren Geräten nicht entsperren"
    const val EINSTELLUNG_TEXT = "Ist die Einstellung an, lässt sich der Chat auf einem Gerät mit Hinweisen auf Root nicht mehr öffnen. Sonst erscheint beim Start eine Warnung."
    const val GESPERRT = "Du hast eingestellt, dass Sicherer Chat sich auf unsicheren Geräten nicht entsperren lässt. Auf diesem Gerät gibt es Hinweise auf Root. Dein Konto bleibt auf deinen anderen Geräten erhalten; die Daten auf diesem Gerät kannst du löschen."
}
