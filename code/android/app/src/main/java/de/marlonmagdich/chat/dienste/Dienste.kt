package de.marlonmagdich.chat.dienste

import android.content.Context
import de.marlonmagdich.chat.Anwendung
import de.marlonmagdich.chat.BuildConfig
import de.marlonmagdich.chat.logik.Adressen
import de.marlonmagdich.chat.logik.AppModell
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.io.File

/** Wiring of the platform services into the core configuration. */
object Dienste {
    /**
     * Production: chat.marlonmagdich.de over Tor to the onion service (D-34). Debug builds for UI
     * tests may point at a local test server (`CHAT_TESTSERVER`, no onion → core allows loopback only).
     */
    fun konfiguration(a: Anwendung): AppModell.Konfiguration {
        val test = BuildConfig.TESTSERVER
        val aktivitaet = { a.vordergrundAktivitaet }
        return AppModell.Konfiguration(
            server = test.ifEmpty { Adressen.WEBSEITE },
            onion = if (test.isEmpty()) Adressen.ONION else null,
            verzeichnis = File(a.noBackupFilesDir, "chat"),
            plattform = Geraeteschluessel(a, aktivitaet),
            passkeys = if (Passkeydienst.verfuegbar) Passkeydienst(aktivitaet) else null,
            linkspeicher = Linkablage(a),
            attestierung = if (Attestierungsdienst.verfuegbar) Attestierungsdienst(a) else null,
        )
    }

    private val pushBereich = MainScope()
    private var pushWiederholung: Job? = null

    /**
     * FCM token → server once unlocked (AppModell.pushAnmelden). Google's services often fail once right
     * after the installation (seen with the release build on a fresh emulator): retried after 30 s, 2 and
     * 8 minutes, and by [Anwendung] whenever the app comes to the foreground.
     */
    fun pushStarten(a: Anwendung, versuch: Int = 0) {
        pushWiederholung?.cancel()
        Pushdienst.starten(a, { token -> pushBereich.launch { a.app.pushTokenErhalten(token) } }, {
            a.app.pushFehler = true
            if (versuch < 3) {
                pushWiederholung?.cancel()
                pushWiederholung = pushBereich.launch {
                    delay(30_000L shl (2 * versuch))
                    pushWiederholung = null
                    pushStarten(a, versuch + 1)
                }
            }
        })
    }

    fun biometrieVerfuegbar(c: Context) = Biometrie.verfuegbar(c)
}
