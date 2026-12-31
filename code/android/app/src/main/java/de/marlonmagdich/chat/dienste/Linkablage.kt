package de.marlonmagdich.chat.dienste

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import de.marlonmagdich.chat.logik.Linkspeicher
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Waiting invite links (FE-15), AES-GCM with a Keystore key: before registration there is no store,
 * and a locked one cannot be written. Not in backups. Failures only lose the link, never the start.
 */
class Linkablage(c: Context) : Linkspeicher {
    private val datei = AtomicFile(File(c.noBackupFilesDir, "einladung"))

    override fun lesen(): String? {
        if (!datei.baseFile.exists()) return null
        return try {
            val b = datei.readFully()
            val cipher = Cipher.getInstance(VERFAHREN)
            cipher.init(Cipher.DECRYPT_MODE, schluessel(), GCMParameterSpec(128, b, 0, IV))
            String(cipher.doFinal(b, IV, b.size - IV))
        } catch (_: Exception) {
            loeschen()
            null
        }
    }

    override fun schreiben(text: String) {
        try {
            val cipher = Cipher.getInstance(VERFAHREN)
            cipher.init(Cipher.ENCRYPT_MODE, schluessel())
            val daten = cipher.iv + cipher.doFinal(text.toByteArray())
            val s = datei.startWrite()
            try {
                s.write(daten)
                datei.finishWrite(s)
            } catch (e: Exception) {
                datei.failWrite(s)
                throw e
            }
        } catch (_: Exception) {
            loeschen()
        }
    }

    override fun loeschen() = datei.delete()

    private fun schluessel(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
            init(
                KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .build(),
            )
            generateKey()
        }
    }

    private companion object {
        const val ALIAS = "de.marlonmagdich.chat.einladung"
        const val VERFAHREN = "AES/GCM/NoPadding"
        const val IV = 12
    }
}
