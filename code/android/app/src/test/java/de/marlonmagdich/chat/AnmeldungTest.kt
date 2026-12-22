package de.marlonmagdich.chat

import androidx.biometric.BiometricPrompt
import de.marlonmagdich.chat.dienste.Biometrie
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.Entsperrwege
import java.nio.file.Files
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.klient.Einstellungen
import uniffi.klient.Entsperrweg
import uniffi.klient.Klient
import uniffi.klient.NoHandle

/** Setup of the fingerprint (FE-04) and push registration after the unlock (FE-05) with a fake core. */
class AnmeldungTest {
    private class FalscherKlient : Klient(NoHandle) {
        val begonnen = CompletableDeferred<Unit>()
        val weiter = CompletableDeferred<Unit>()
        val angemeldet = CompletableDeferred<String>()
        var eingerichtet = 0

        override suspend fun pushSetzen(art: String, ziel: String, ton: String) {
            begonnen.complete(Unit)
            weiter.await()
            angemeldet.complete("$art $ziel")
        }
        override suspend fun geraetEinrichten() { eingerichtet++ }
        override suspend fun synchronisieren() = Unit
        override suspend fun einstellungen(): Einstellungen = throw IllegalStateException()
        override fun entsperrwege(): List<Entsperrweg> = emptyList()
    }

    private fun erfolg(): Biometrie.Ergebnis {
        val bau = BiometricPrompt.AuthenticationResult::class.java.declaredConstructors.single().apply { isAccessible = true }
        return Biometrie.Ergebnis.Erfolg(bau.newInstance(null, 2) as BiometricPrompt.AuthenticationResult)
    }

    @Test
    fun erfolgreicherScanRichtetEin() = runBlocking {
        val k = FalscherKlient()
        val m = Entsperrwege(k)
        m.geraetEinrichten { Biometrie.antwort(erfolg()) }
        assertEquals(1, k.eingerichtet)
        assertNull(m.fehler)
        m.geraetEinrichten { Biometrie.antwort(Biometrie.Ergebnis.Abgebrochen) }
        assertEquals(1, k.eingerichtet)
        // No activity: a message, never silence.
        assertTrue(!Biometrie.freigeben(null).isNullOrEmpty())
    }

    /** The unlock screen disappears with the phase change; the registration must finish anyway. */
    @Test
    fun pushAnmeldungUeberlebtDenEntsperrbildschirm() = runBlocking {
        val app = AppModell(
            AppModell.Konfiguration(server = "http://127.0.0.1:9", onion = null, verzeichnis = Files.createTempDirectory("anmeldung").toFile()),
            CoroutineScope(SupervisorJob() + Dispatchers.Default),
        )
        val k = FalscherKlient()
        AppModell::class.java.getDeclaredMethod("setKlient", Klient::class.java).apply { isAccessible = true }.invoke(app, k)
        app.pushTokenErhalten("token")
        val bildschirm = launch(Dispatchers.Default) { app.entsperrt() }
        withTimeout(10_000) { k.begonnen.await() }
        bildschirm.cancelAndJoin()
        k.weiter.complete(Unit)
        assertEquals("fcm token", withTimeout(5_000) { k.angemeldet.await() })
    }
}
