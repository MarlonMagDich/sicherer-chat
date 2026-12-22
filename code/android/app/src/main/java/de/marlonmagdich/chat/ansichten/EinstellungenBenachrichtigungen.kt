package de.marlonmagdich.chat.ansichten

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LifecycleResumeEffect
import de.marlonmagdich.chat.gestaltung.Blatt
import de.marlonmagdich.chat.gestaltung.Fehlerzeile
import de.marlonmagdich.chat.gestaltung.Fliesstext
import de.marlonmagdich.chat.gestaltung.Geruest
import de.marlonmagdich.chat.gestaltung.Karte
import de.marlonmagdich.chat.gestaltung.Knopf
import de.marlonmagdich.chat.gestaltung.Knopfart
import de.marlonmagdich.chat.gestaltung.Warnkasten
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.Benachrichtigungen
import de.marlonmagdich.chat.logik.Benachrichtigungston
import de.marlonmagdich.chat.logik.Chatquittungen
import de.marlonmagdich.chat.logik.Geruestart
import de.marlonmagdich.chat.logik.Quittungstexte
import de.marlonmagdich.chat.logik.Stummschaltung
import kotlinx.coroutines.launch
import uniffi.klient.Klient

/** „Stummschalten“ card in the contact and group info (BA-30); [stand] reloads after sync. */
@Composable
fun StummKarte(k: Klient, gruppe: String, stand: Int, gruppenchat: Boolean) {
    val modell = remember(k, gruppe) { Stummschaltung(k, gruppe) }
    val bereich = rememberCoroutineScope()
    LaunchedEffect(modell, stand) { modell.laden() }
    Karte(Modifier.testTag("stumm-karte")) {
        Schalter("Stummschalten", modell.an, tag = "stummschalten") { an ->
            bereich.launch { modell.setzen(an) }
        }
        Fliesstext(
            if (gruppenchat) {
                "Neue Nachrichten dieser Gruppe lösen keine Benachrichtigung aus. Gilt für alle deine Geräte."
            } else {
                "Neue Nachrichten dieses Chats lösen keine Benachrichtigung aus. Gilt für alle deine Geräte."
            },
            leise = true, klein = true,
        )
        Fehlerzeile(modell.fehler)
    }
}

/** „Lesebestätigungen“ card in the contact and group info (AE-23): own choice or the global switch. */
@Composable
fun QuittungKarte(app: AppModell, k: Klient, gruppe: String, gruppenchat: Boolean) {
    val modell = remember(k, gruppe) { Chatquittungen(k, gruppe) }
    val bereich = rememberCoroutineScope()
    // The contact switching theirs off arrives as a chat change.
    LaunchedEffect(modell, app.chatStaende[gruppe]) { modell.laden() }
    Karte(Modifier.testTag("quittung-karte")) {
        val e = modell.einstellung
        if (e != null) {
            Menueauswahl(
                Quittungstexte.TITEL, Quittungstexte.wahl(modell.standard), e.eigeneWahl,
                tag = "chat-lesebestaetigungen", aktiv = !modell.laeuft,
            ) { w -> bereich.launch { modell.setzen(w) } }
            if (e.partnerAus) Fliesstext(Quittungstexte.PARTNER_AUS, Modifier.testTag("partner-aus"), klein = true)
        } else if (modell.fehler == null) {
            Geruest(Geruestart.ZEILEN, anzahl = 1)
        }
        Fliesstext(if (gruppenchat) Quittungstexte.GRUPPE else Quittungstexte.EINZELN, leise = true, klein = true)
        Fehlerzeile(modell.fehler)
    }
}

/** Whether Android lets the app show notifications (permission on API 33+ and the app switch). */
fun benachrichtigungenErlaubt(c: Context): Boolean {
    if (Build.VERSION.SDK_INT >= 33 &&
        ContextCompat.checkSelfPermission(c, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
    ) {
        return false
    }
    return NotificationManagerCompat.from(c).areNotificationsEnabled()
}

/** „Benachrichtigungen“ (BA-30, AE-21): on/off, sound and vibration of this device. */
@Composable
fun BenachrichtigungenAnsicht(app: AppModell) {
    val c = LocalContext.current
    val bereich = rememberCoroutineScope()
    var erlaubt by remember { mutableStateOf(benachrichtigungenErlaubt(c)) }
    // Re-check when coming back from the Android settings.
    LifecycleResumeEffect(Unit) {
        erlaubt = benachrichtigungenErlaubt(c)
        onPauseOrDispose {}
    }
    val anfrage = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        erlaubt = benachrichtigungenErlaubt(c)
        bereich.launch { app.benachrichtigungenSetzen(c, true) }
    }
    fun einschalten(an: Boolean) {
        if (an && Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(c, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            anfrage.launch(Manifest.permission.POST_NOTIFICATIONS)
        } else {
            bereich.launch { app.benachrichtigungenSetzen(c, an) }
        }
    }
    Column(Modifier.fillMaxSize()) {
        Kopfzeile("Benachrichtigungen")
        Blatt(Modifier.weight(1f).fillMaxWidth().testTag("benachrichtigungen")) {
            Einstellungskarte("Benachrichtigungen", Benachrichtigungen.HILFE) {
                Schalter("Benachrichtigungen", Benachrichtigungen.an, tag = "benachrichtigungen-an") { einschalten(it) }
                if (!Benachrichtigungen.an) {
                    Fliesstext(Benachrichtigungen.AUS_TEXT, klein = true)
                } else if (!erlaubt) {
                    Warnkasten(Benachrichtigungen.BLOCKIERT, Modifier.testTag("benachrichtigungen-blockiert"))
                    Knopf("Android-Einstellungen öffnen", Modifier.testTag("android-einstellungen"), Knopfart.ZWEIT) {
                        try {
                            c.startActivity(
                                Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                                    .putExtra(Settings.EXTRA_APP_PACKAGE, c.packageName)
                                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                            )
                        } catch (_: Exception) {
                            // No settings screen for it on this device: nothing to open.
                        }
                    }
                } else if (app.pushFehler) {
                    Warnkasten(Benachrichtigungen.OHNE_GOOGLE, Modifier.testTag("benachrichtigungen-ohne-google"))
                } else if (app.pushAnmeldungFehlt) {
                    Warnkasten(Benachrichtigungen.ANMELDUNG_FEHLT, Modifier.testTag("benachrichtigungen-anmeldung-fehlt"))
                }
            }
            if (Benachrichtigungen.an) {
                Einstellungskarte("Ton und Vibration", "Gilt nur für dieses Gerät.") {
                    Menueauswahl(
                        "Ton", Benachrichtigungston.entries.map { it to it.text }, Benachrichtigungen.ton, tag = "benachrichtigungen-ton",
                    ) { Benachrichtigungen.tonSetzen(c, it) }
                    Schalter("Vibration", Benachrichtigungen.vibration, tag = "benachrichtigungen-vibration") {
                        Benachrichtigungen.vibrationSetzen(c, it)
                    }
                }
            }
        }
    }
}
