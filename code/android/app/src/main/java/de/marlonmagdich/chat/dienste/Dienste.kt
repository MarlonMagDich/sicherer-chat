package de.marlonmagdich.chat.dienste

import android.content.Context
import de.marlonmagdich.chat.BuildConfig
import de.marlonmagdich.chat.logik.Adressen
import de.marlonmagdich.chat.logik.AppModell
import java.io.File

/** Wiring of the platform services into the core configuration. */
object Dienste {
    /**
     * Production: chat.marlonmagdich.de over Tor to the onion service (D-34). Debug builds for UI
     * tests may point at a local test server (`CHAT_TESTSERVER`, no onion → core allows loopback only).
     */
    fun konfiguration(c: Context): AppModell.Konfiguration {
        val test = BuildConfig.TESTSERVER
        return AppModell.Konfiguration(
            server = test.ifEmpty { Adressen.WEBSEITE },
            onion = if (test.isEmpty()) Adressen.ONION else null,
            verzeichnis = File(c.noBackupFilesDir, "chat"),
        )
    }

    fun pushStarten(c: Context) {}
}
