package de.marlonmagdich.chat.dienste

import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import androidx.biometric.BiometricPrompt
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.spec.MGF1ParameterSpec
import java.security.spec.X509EncodedKeySpec
import javax.crypto.Cipher
import javax.crypto.spec.OAEPParameterSpec
import javax.crypto.spec.PSource
import uniffi.klient.PlattformFehler
import uniffi.klient.Plattformschluessel

/**
 * Device key in the Android Keystore (`Plattformschluessel`), in StrongBox where available:
 * RSA-2048 with OAEP wraps the 32-byte key-encryption key of the store. Wrapping uses only the
 * public key (no prompt); unwrapping needs a strong biometric scan for every use
 * (`setUserAuthenticationRequired`, timeout 0) and the key is invalidated when biometrics are
 * re-enrolled → unlock with the passphrase. Keystore keys never leave the device: no cloud
 * backup, no device transfer, gone on a new phone.
 */
class Geraeteschluessel(private val kontext: Context, private val aktivitaet: () -> androidx.fragment.app.FragmentActivity?) : Plattformschluessel {

    companion object {
        const val ALIAS = "de.marlonmagdich.chat.geraeteschluessel"
        private const val VERFAHREN = "RSA/ECB/OAEPWithSHA-256AndMGF1Padding"
        // Keystore supports only MGF1 with SHA-1 for OAEP by default; the label digest is SHA-256.
        private val OAEP = OAEPParameterSpec("SHA-256", "MGF1", MGF1ParameterSpec.SHA1, PSource.PSpecified.DEFAULT)

        fun strongBoxVorhanden(c: Context): Boolean =
            c.packageManager.hasSystemFeature(PackageManager.FEATURE_STRONGBOX_KEYSTORE)

        private fun keystore() = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

        /** Where the existing key lives (review check): „StrongBox“, „TEE“, „Software“ or null. */
        fun ablage(): String? {
            val ks = keystore()
            val k = ks.getKey(ALIAS, null) as? PrivateKey ?: return null
            val info = KeyFactory.getInstance(k.algorithm, "AndroidKeyStore").getKeySpec(k, KeyInfo::class.java)
            return if (Build.VERSION.SDK_INT >= 31) {
                when (info.securityLevel) {
                    KeyProperties.SECURITY_LEVEL_STRONGBOX -> "StrongBox"
                    KeyProperties.SECURITY_LEVEL_TRUSTED_ENVIRONMENT -> "TEE"
                    else -> "Software"
                }
            } else {
                @Suppress("DEPRECATION")
                if (info.isInsideSecureHardware) "Sichere Hardware" else "Software"
            }
        }
    }

    override fun verpacken(daten: ByteArray): ByteArray {
        val ks = keystore()
        if (!ks.containsAlias(ALIAS)) anlegen()
        val oeffentlich = ks.getCertificate(ALIAS)?.publicKey ?: throw fehler("Der Geräteschlüssel ist nicht lesbar.")
        // Re-create the public key outside the Keystore provider: encrypting needs no authentication.
        val frei = KeyFactory.getInstance(oeffentlich.algorithm).generatePublic(X509EncodedKeySpec(oeffentlich.encoded))
        return try {
            Cipher.getInstance(VERFAHREN).run {
                init(Cipher.ENCRYPT_MODE, frei, OAEP)
                doFinal(daten)
            }
        } catch (e: Exception) {
            throw fehler("Verschlüsseln mit dem Geräteschlüssel ist fehlgeschlagen: ${e.javaClass.simpleName}")
        }
    }

    override fun entpacken(verpackt: ByteArray): ByteArray {
        val privat = keystore().getKey(ALIAS, null) as? PrivateKey
            ?: throw fehler("Auf diesem Gerät ist kein Geräteschlüssel mehr vorhanden. Bitte mit der Passphrase entsperren.")
        val cipher = Cipher.getInstance(VERFAHREN)
        try {
            cipher.init(Cipher.DECRYPT_MODE, privat, OAEP)
        } catch (e: KeyPermanentlyInvalidatedException) {
            // Biometrics changed since setup: the key is useless now.
            loeschen()
            throw fehler("Der Geräteschlüssel ist ungültig, weil sich Fingerabdruck oder Gesicht geändert haben.")
        } catch (e: Exception) {
            throw fehler("Der Geräteschlüssel ist nicht nutzbar: ${e.javaClass.simpleName}")
        }
        val a = aktivitaet() ?: throw fehler("Keine sichtbare App für die Abfrage.")
        return when (val e = Biometrie.blockierend(a, "Sicherer Chat entsperren", "Passphrase verwenden", BiometricPrompt.CryptoObject(cipher))) {
            is Biometrie.Ergebnis.Erfolg -> {
                val c = e.ergebnis.cryptoObject?.cipher ?: throw fehler("Antwort ohne Schlüssel")
                try {
                    c.doFinal(verpackt)
                } catch (x: Exception) {
                    throw fehler("Entschlüsseln fehlgeschlagen: ${x.javaClass.simpleName}")
                }
            }
            Biometrie.Ergebnis.Abgebrochen -> throw PlattformFehler.Abgebrochen()
            is Biometrie.Ergebnis.Fehler -> throw fehler("Biometrie: ${e.code}")
        }
    }

    override fun loeschen() {
        try {
            keystore().deleteEntry(ALIAS)
        } catch (_: Exception) {
        }
    }

    private fun anlegen() {
        if (!Biometrie.verfuegbar(kontext)) throw fehler("Dieses Gerät hat keinen Fingerabdruck und keine Gesichtserkennung eingerichtet.")
        val mitStrongBox = strongBoxVorhanden(kontext)
        try {
            erzeugen(mitStrongBox)
        } catch (e: StrongBoxUnavailableException) {
            erzeugen(false)
        } catch (e: Exception) {
            if (mitStrongBox) erzeugen(false) else throw fehler("Der Geräteschlüssel ließ sich nicht anlegen: ${e.javaClass.simpleName}")
        }
    }

    private fun erzeugen(strongBox: Boolean) {
        val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_DECRYPT or KeyProperties.PURPOSE_ENCRYPT)
            .setKeySize(2048)
            .setDigests(KeyProperties.DIGEST_SHA256, KeyProperties.DIGEST_SHA1)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_RSA_OAEP)
            .setUserAuthenticationRequired(true)
            .setInvalidatedByBiometricEnrollment(true)
            .setIsStrongBoxBacked(strongBox)
            .apply {
                if (Build.VERSION.SDK_INT >= 30) {
                    setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
                } else {
                    @Suppress("DEPRECATION")
                    setUserAuthenticationValidityDurationSeconds(-1)
                }
            }
            .build()
        KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_RSA, "AndroidKeyStore").run {
            initialize(spec)
            generateKeyPair()
        }
    }

    /** The core shows its own German text for platform errors; `grund` is only for its log. */
    private fun fehler(grund: String) = PlattformFehler.Fehlgeschlagen(grund)
}
