package de.marlonmagdich.chat.dienste

import android.content.Context
import android.os.Handler
import android.os.Looper
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricManager.Authenticators.BIOMETRIC_STRONG
import androidx.biometric.BiometricPrompt
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.coroutines.resume
import kotlinx.coroutines.suspendCancellableCoroutine

/** Biometric availability and prompts (BiometricPrompt, class 3 „strong“ biometrics only). */
object Biometrie {
    /** Device has strong biometrics enrolled. */
    fun verfuegbar(c: Context): Boolean =
        BiometricManager.from(c).canAuthenticate(BIOMETRIC_STRONG) == BiometricManager.BIOMETRIC_SUCCESS

    /** Hardware present but nothing enrolled. */
    fun nichtEingerichtet(c: Context): Boolean =
        BiometricManager.from(c).canAuthenticate(BIOMETRIC_STRONG) == BiometricManager.BIOMETRIC_ERROR_NONE_ENROLLED

    /** Button and setting label: Android does not say which biometric is used. */
    const val NAME = "Fingerabdruck/Gesicht"

    sealed interface Ergebnis {
        data class Erfolg(val ergebnis: BiometricPrompt.AuthenticationResult) : Ergebnis
        data object Abgebrochen : Ergebnis
        data class Fehler(val code: Int, val text: String) : Ergebnis
    }

    /**
     * Only the user's own cancel stays silent. `ERROR_CANCELED` comes from the system (sensor
     * busy, prompt dismissed by the device, FE-04 on a Samsung S25+) and must show a message with
     * its code instead of looking like „nothing happened“.
     */
    fun vomNutzer(code: Int): Boolean =
        code == BiometricPrompt.ERROR_USER_CANCELED || code == BiometricPrompt.ERROR_NEGATIVE_BUTTON

    private fun info(titel: String, abbrechen: String): BiometricPrompt.PromptInfo =
        BiometricPrompt.PromptInfo.Builder()
            .setTitle(titel)
            .setNegativeButtonText(abbrechen)
            .setAllowedAuthenticators(BIOMETRIC_STRONG)
            .setConfirmationRequired(false)
            .build()

    private fun starten(
        a: FragmentActivity,
        titel: String,
        abbrechen: String,
        krypto: BiometricPrompt.CryptoObject?,
        fertig: (Ergebnis) -> Unit,
    ) {
        val rueckruf = object : BiometricPrompt.AuthenticationCallback() {
            override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) = fertig(Ergebnis.Erfolg(result))
            override fun onAuthenticationError(code: Int, text: CharSequence) {
                fertig(if (vomNutzer(code)) Ergebnis.Abgebrochen else Ergebnis.Fehler(code, text.toString()))
            }
            // A single failed scan keeps the prompt open; the system counts and locks out itself.
        }
        val p = BiometricPrompt(a, ContextCompat.getMainExecutor(a), rueckruf)
        if (krypto != null) p.authenticate(info(titel, abbrechen), krypto) else p.authenticate(info(titel, abbrechen))
    }

    /** Prompt from a coroutine on the main thread (setup check, AE-17). */
    suspend fun fragen(a: FragmentActivity, titel: String, abbrechen: String = "Abbrechen"): Ergebnis =
        suspendCancellableCoroutine { k -> starten(a, titel, abbrechen, null) { if (k.isActive) k.resume(it) } }

    /**
     * Prompt from a Rust worker thread: shows it on the main thread and blocks the caller until it
     * is answered (the core calls platform callbacks synchronously, like on iOS).
     */
    fun blockierend(a: FragmentActivity, titel: String, abbrechen: String, krypto: BiometricPrompt.CryptoObject): Ergebnis {
        check(Looper.myLooper() != Looper.getMainLooper()) { "Biometrie nicht auf dem Hauptthread blockieren" }
        val fertig = CountDownLatch(1)
        var ergebnis: Ergebnis = Ergebnis.Abgebrochen
        Handler(Looper.getMainLooper()).post {
            starten(a, titel, abbrechen, krypto) {
                ergebnis = it
                fertig.countDown()
            }
        }
        if (!fertig.await(5, TimeUnit.MINUTES)) return Ergebnis.Abgebrochen
        return ergebnis
    }

    /**
     * Asks for biometrics right when the user sets it up (AE-17): a first scan happens here, not
     * at the first unlock. null = granted, "" = cancelled, otherwise a German error text.
     * Never chain it with `?: ""`: that turned every successful scan into a silent cancel (FE-04).
     */
    suspend fun freigeben(a: FragmentActivity?): String? {
        if (a == null) return "Das hat nicht geklappt. Bitte öffne die App neu und versuche es noch einmal."
        if (!verfuegbar(a)) {
            return if (nichtEingerichtet(a)) {
                "Auf diesem Telefon ist kein Fingerabdruck und keine Gesichtserkennung eingerichtet. Du kannst sie in den Android-Einstellungen unter „Sicherheit“ einrichten."
            } else {
                "Dieses Telefon unterstützt kein sicheres Entsperren mit Fingerabdruck oder Gesicht."
            }
        }
        return antwort(fragen(a, "Entsperren mit Fingerabdruck/Gesicht einrichten"))
    }

    /** Prompt result as the answer of [freigeben]. */
    internal fun antwort(e: Ergebnis): String? = when (e) {
        is Ergebnis.Erfolg -> null
        Ergebnis.Abgebrochen -> ""
        is Ergebnis.Fehler -> "Das hat nicht geklappt (${e.text}, Code ${e.code}). Bitte versuche es noch einmal."
    }
}
