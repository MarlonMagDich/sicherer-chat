package de.marlonmagdich.chat.dienste

import android.content.Context
import de.marlonmagdich.chat.Anwendung
import de.marlonmagdich.chat.BuildConfig
import de.marlonmagdich.chat.logik.Adressen
import de.marlonmagdich.chat.logik.AppModell
import kotlinx.coroutines.MainScope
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
            attestierung = if (Attestierungsdienst.verfuegbar) Attestierungsdienst(a) else null,
        )
    }

    /** FCM token → server once unlocked (AppModell.pushAnmelden). */
    fun pushStarten(a: Anwendung) {
        val bereich = MainScope()
        Pushdienst.starten(a, { token -> bereich.launch { a.app.pushTokenErhalten(token) } }, { a.app.pushFehler = true })
    }

    fun biometrieVerfuegbar(c: Context) = Biometrie.verfuegbar(c)
}
