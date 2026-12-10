package de.marlonmagdich.chat.dienste

import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import java.io.File

/**
 * Own root checks (BA-25 T04), the Android counterpart of the iOS jailbreak checks. They feed
 * `warnung` of the Play Integrity attestation; the server combines it with Google's verdict
 * (MEETS_DEVICE_INTEGRITY etc.) into the device level contacts see. Locally they drive the
 * start warning and the setting „Auf unsicheren Geräten nicht entsperren“.
 *
 * A clean result proves nothing (Magisk with DenyList/Zygisk hides most traces) – the texts say so.
 */
object Geraetepruefung {
    /** Root managers and hooking frameworks; visible through `<queries>` in the manifest. */
    val PAKETE = listOf(
        "com.topjohnwu.magisk", "io.github.huskydg.magisk", "io.github.vvb2060.magisk",
        "me.weishu.kernelsu", "me.bmax.apatch", "eu.chainfire.supersu", "com.noshufou.android.su",
        "com.koushikdutta.superuser", "com.kingroot.kinguser", "de.robv.android.xposed.installer",
        "org.lsposed.manager", "com.saurik.substrate",
    )

    private val SU_ORDNER = listOf(
        "/system/bin", "/system/xbin", "/sbin", "/system/sd/xbin", "/system/bin/failsafe",
        "/data/local/xbin", "/data/local/bin", "/data/local", "/su/bin", "/data/adb/ksu/bin", "/data/adb/ap/bin",
    )

    private val SPUREN = listOf("/data/adb/magisk", "/data/adb/ksu", "/data/adb/ap", "/sbin/.magisk", "/cache/.disable_magisk", "/system/app/Superuser.apk")

    private val EINGESCHLEUST = listOf("frida", "xposed", "lsposed", "substrate", "riru", "zygisk", "edxp")

    @Volatile private var ergebnis: Boolean? = null

    /** Result for this launch (computed once; the checks touch the file system). */
    fun verdacht(c: Context): Boolean = ergebnis ?: befund(c).isNotEmpty().also { ergebnis = it }

    /** Names of the checks that hit (for tests and logs; never sent anywhere). */
    fun befund(c: Context): List<String> = buildList {
        if (suVorhanden()) add("su")
        if (SPUREN.any { lesbar(it) }) add("spuren")
        if (paketVorhanden(c.packageManager)) add("paket")
        if (Build.TAGS?.contains("test-keys") == true) add("test-keys")
        if (eigenschaft("ro.debuggable") == "1" || eigenschaft("ro.secure") == "0") add("eigenschaften")
        if (eingeschleust()) add("eingeschleust")
    }

    private fun lesbar(pfad: String) = try {
        File(pfad).exists()
    } catch (_: SecurityException) {
        false
    }

    private fun suVorhanden(): Boolean {
        val pfad = System.getenv("PATH").orEmpty().split(':').filter { it.isNotEmpty() }
        return (SU_ORDNER + pfad).distinct().any { lesbar("$it/su") }
    }

    private fun paketVorhanden(pm: PackageManager) = PAKETE.any {
        try {
            pm.getPackageInfo(it, 0)
            true
        } catch (_: PackageManager.NameNotFoundException) {
            false
        }
    }

    /** System property via `getprop` reflection (android.os.SystemProperties is hidden API). */
    private fun eigenschaft(name: String): String? = try {
        Class.forName("android.os.SystemProperties").getMethod("get", String::class.java).invoke(null, name) as? String
    } catch (_: Exception) {
        null
    }

    /** Hooking libraries mapped into this process (Frida, Xposed/LSPosed, Zygisk modules). */
    private fun eingeschleust(): Boolean {
        val karte = try {
            File("/proc/self/maps").readText().lowercase()
        } catch (_: Exception) {
            return false
        }
        if (EINGESCHLEUST.any { karte.contains(it) }) return true
        return try {
            Class.forName("de.robv.android.xposed.XposedBridge")
            true
        } catch (_: Throwable) {
            false
        }
    }
}
