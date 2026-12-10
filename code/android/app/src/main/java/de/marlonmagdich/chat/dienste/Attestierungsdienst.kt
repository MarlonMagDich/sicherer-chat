package de.marlonmagdich.chat.dienste

import android.content.Context
import android.util.Base64
import com.google.android.gms.tasks.Tasks
import com.google.android.play.core.integrity.IntegrityManagerFactory
import com.google.android.play.core.integrity.StandardIntegrityManager
import de.marlonmagdich.chat.BuildConfig
import uniffi.klient.AttestNachweis
import uniffi.klient.Attestierung
import uniffi.klient.PlattformFehler
import java.util.concurrent.TimeUnit

/**
 * Play Integrity client (`Attestierung`, D-27): standard request with `requestHash` = base64url
 * (no padding) of the SHA-256 the core passes; the server verifies the token with Google and
 * stores only the device level („App (geprüft)“ / „Gerät mit Warnung“). `warnung`: result of
 * the own root checks ([Geraetepruefung], BA-25 T04). Without a cloud project number (debug/CI
 * builds) attestation fails and the server records a warning, as on the iOS simulator.
 */
class Attestierungsdienst(private val kontext: Context) : Attestierung {
    private val manager = IntegrityManagerFactory.createStandard(kontext.applicationContext)
    @Volatile private var anbieter: StandardIntegrityManager.StandardIntegrityTokenProvider? = null

    companion object {
        val verfuegbar: Boolean get() = BuildConfig.INTEGRITY_PROJEKT != 0L
    }

    private fun anbieter(): StandardIntegrityManager.StandardIntegrityTokenProvider {
        anbieter?.let { return it }
        val anfrage = StandardIntegrityManager.PrepareIntegrityTokenRequest.builder()
            .setCloudProjectNumber(BuildConfig.INTEGRITY_PROJEKT)
            .build()
        return Tasks.await(manager.prepareIntegrityToken(anfrage), 60, TimeUnit.SECONDS).also { anbieter = it }
    }

    override fun attestieren(clientDatenHash: ByteArray): AttestNachweis {
        if (!verfuegbar) throw PlattformFehler.Fehlgeschlagen("Play Integrity nicht eingerichtet")
        val hash = Base64.encodeToString(clientDatenHash, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)
        return try {
            val anfrage = StandardIntegrityManager.StandardIntegrityTokenRequest.builder().setRequestHash(hash).build()
            val token = Tasks.await(anbieter().request(anfrage), 60, TimeUnit.SECONDS)
            AttestNachweis("google", token.token(), Geraetepruefung.verdacht(kontext))
        } catch (e: Exception) {
            anbieter = null // a stale provider must be prepared again
            throw PlattformFehler.Fehlgeschlagen("Play Integrity: ${e.javaClass.simpleName}")
        }
    }
}
