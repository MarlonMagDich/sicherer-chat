package de.marlonmagdich.chat.ansichten

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.LifecycleResumeEffect
import de.marlonmagdich.chat.dienste.Biometrie
import de.marlonmagdich.chat.dienste.Passkeydienst
import de.marlonmagdich.chat.gestaltung.Abschnitt
import de.marlonmagdich.chat.gestaltung.Auswahl
import de.marlonmagdich.chat.gestaltung.Blatt
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.gestaltung.Feld
import de.marlonmagdich.chat.gestaltung.Fehlerzeile
import de.marlonmagdich.chat.gestaltung.Fliesstext
import de.marlonmagdich.chat.gestaltung.Karte
import de.marlonmagdich.chat.gestaltung.Knopf
import de.marlonmagdich.chat.gestaltung.Knopfart
import de.marlonmagdich.chat.gestaltung.Marke
import de.marlonmagdich.chat.gestaltung.Markenton
import de.marlonmagdich.chat.gestaltung.Meldungszeile
import de.marlonmagdich.chat.gestaltung.Schrift
import de.marlonmagdich.chat.gestaltung.Titel
import de.marlonmagdich.chat.gestaltung.Tokens
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.Entsperren
import de.marlonmagdich.chat.logik.Entsperrwege
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.klient.Entsperrart
import uniffi.klient.Klient
import uniffi.klient.TorPhase
import uniffi.klient.torTexte

/** Unlocked, Tor still starting (AE-23); the app opens by itself once it is connected. */
@Composable
private fun TorWarten(app: AppModell) {
    val bereich = rememberCoroutineScope()
    val s = app.tor
    Fliesstext("Entsperrt – Tor wird aufgebaut…", Modifier.testTag("entsperrt-warte-auf-tor"))
    if (s?.phase == TorPhase.FEHLER) {
        Fliesstext(s.text, klein = true, farbe = Farbe.gefahr)
        Knopf(torTexte().erneutVersuchen, art = Knopfart.ZWEIT, laeuft = app.torVersuchLaeuft) {
            bereich.launch { app.torErneutVersuchen() }
        }
    } else if (s != null) {
        TorFortschritt(s)
    }
}

/** Lock screen: biometrics by itself (AE-23), passkey, passphrase; unlocking does not wait for Tor. */
@Composable
fun EntsperrenAnsicht(app: AppModell, klient: Klient) {
    val modell = remember(klient) { Entsperren(klient) }
    val bereich = rememberCoroutineScope()
    var vergessen by remember { mutableStateOf(false) }
    val fokus = remember { FocusRequester() }
    var jetzt by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(modell.wartenBisMs) {
        while (modell.wartet()) {
            jetzt = System.currentTimeMillis()
            delay(1000)
        }
        jetzt = System.currentTimeMillis()
    }
    // Without biometrics the passphrase field gets the focus.
    LaunchedEffect(Unit) { if (!modell.mitGeraet) runCatching { fokus.requestFocus() } }

    fun versuchen(weg: Entsperren.Weg) {
        bereich.launch { if (modell.versuchen(weg)) app.geoeffnet() }
    }

    // AE-23 (replaces AE-17): biometrics right away when set up, once per lock.
    LifecycleResumeEffect(modell) {
        if (modell.startabfrage(app.selbstGesperrt)) versuchen(Entsperren.Weg.GERAET)
        onPauseOrDispose { }
    }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { modell.verlassen() }

    Blatt {
        if (app.wartetAufTor) {
            TorWarten(app)
            return@Blatt
        }
        if (modell.geoeffnet) {
            Row(
                Modifier.fillMaxWidth().heightIn(min = 200.dp).testTag("wird-geoeffnet"),
                horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp, Alignment.CenterHorizontally),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp, color = Farbe.text)
                Fliesstext("Chats werden geöffnet …", leise = true)
            }
            return@Blatt
        }
        Titel("Gesperrt", Modifier.testTag("gesperrt"))
        Fliesstext("Deine Chats sind auf diesem Gerät verschlüsselt. Entsperre sie, um sie zu öffnen.", leise = true)
        if (modell.mitGeraet) {
            Knopf(
                "Mit Fingerabdruck/Gesicht entsperren", Modifier.testTag("entsperren-geraet"),
                laeuft = modell.laeuft,
            ) { versuchen(Entsperren.Weg.GERAET) }
        }
        if (modell.mitPasskey && Passkeydienst.verfuegbar) {
            Knopf(
                "Mit Passkey entsperren", art = if (modell.mitGeraet) Knopfart.ZWEIT else Knopfart.HAUPT,
                aktiv = !modell.laeuft,
            ) { versuchen(Entsperren.Weg.PASSKEY) }
        }
        Feld(
            "Passphrase", modell.passphrase, { modell.passphrase = it },
            modifier = Modifier.focusRequester(fokus),
            geheim = true, verdeckt = true, tag = "passphrase-eingabe",
        )
        Entsperren.warteText(modell.wartenBisMs, jetzt)?.let { Fliesstext(it, leise = true, klein = true) }
        Knopf(
            if (modell.laeuft) "Wird entsperrt …" else "Entsperren", Modifier.testTag("entsperren"),
            aktiv = modell.passphrase.isNotEmpty() && (modell.wartenBisMs ?: 0) <= jetzt,
            laeuft = modell.laeuft,
        ) { versuchen(Entsperren.Weg.PASSPHRASE) }
        Fehlerzeile(modell.fehler)
        modell.versuche?.let { v -> if (v.hinweis.isNotEmpty() && v.anzahl > 0u) Fliesstext(v.hinweis, leise = true, klein = true) }
        Text(
            "Passphrase vergessen?", style = Schrift.info, color = Farbe.leise,
            modifier = Modifier.clickable(role = Role.Button) { vergessen = true }.padding(vertical = 12.dp),
        )
    }
    if (vergessen) {
        AlertDialog(
            onDismissRequest = { vergessen = false },
            title = { Text("Ohne Passphrase lässt sich nichts wiederherstellen.") },
            text = { Text("Du kannst die Daten auf diesem Gerät löschen und ein neues Konto erstellen oder dieses Gerät neu mit deinem Konto verbinden. Deine Chats und Kontakte auf diesem Gerät sind dann weg.") },
            confirmButton = {
                TextButton({ vergessen = false; app.lokalLoeschen() }) { Text("Daten auf diesem Gerät löschen", color = Farbe.gefahr) }
            },
            dismissButton = { TextButton({ vergessen = false }) { Text("Abbrechen", color = Farbe.text) } },
            containerColor = Farbe.flaeche,
            titleContentColor = Farbe.text,
            textContentColor = Farbe.text,
        )
    }
}

/** Settings → „Entsperren“: ways, notes on keeping passphrase/passkey, auto-lock (T05). */
@Composable
fun EntsperrEinstellungen(modell: Entsperrwege) {
    val bereich = rememberCoroutineScope()
    val c = LocalContext.current
    val a = c as? FragmentActivity
    LaunchedEffect(modell) { modell.laden() }
    Blatt {
        Titel("Entsperren")
        Karte {
            Text("Fingerabdruck/Gesicht (empfohlen)", style = Schrift.kartentitel, color = Farbe.text)
            Fliesstext(
                "Der Schlüssel liegt im Sicherheitschip (StrongBox) bzw. im geschützten Schlüsselspeicher dieses Telefons. Er wird nicht synchronisiert, ist in keinem Backup und funktioniert nur mit deinem Finger bzw. Gesicht auf genau diesem Gerät. Änderst du Fingerabdrücke oder Gesicht, brauchst du einmal die Passphrase.",
                leise = true, klein = true,
            )
            when {
                modell.mitGeraet -> Marke("Eingerichtet", Markenton.GUT)
                Biometrie.verfuegbar(c) -> Knopf("Fingerabdruck/Gesicht einrichten", laeuft = modell.laeuft) {
                    bereich.launch { modell.geraetEinrichten { Biometrie.freigeben(a) } }
                }
                else -> Fliesstext("Auf diesem Gerät ist kein Fingerabdruck und keine Gesichtserkennung eingerichtet.", klein = true)
            }
        }
        if (Passkeydienst.verfuegbar) {
            Karte {
                Text("Passkey oder Sicherheitsschlüssel", style = Schrift.kartentitel, color = Farbe.text)
                Fliesstext("Entsperren mit einem Passkey, z. B. im Google Passwortmanager, oder mit einem Sicherheitsschlüssel wie einem YubiKey.", klein = true)
                Fliesstext(
                    "Hinweis: Passkeys werden meist mit deinen anderen Geräten und dem Konto deines Passwortmanagers synchronisiert. Wer Zugriff auf dieses Konto hat, kann den Passkey nutzen – zusätzlich braucht er aber dieses Gerät. Funktioniert nur mit Passkeys, die die PRF-Erweiterung unterstützen.",
                    leise = true, klein = true,
                )
                Knopf("Passkey hinzufügen", art = Knopfart.ZWEIT, aktiv = !modell.laeuft) { bereich.launch { modell.passkeyHinzufuegen() } }
            }
        }
        Abschnitt("Eingerichtet")
        modell.wege.forEach { w ->
            Karte {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Fliesstext(Entsperrwege.name(w), Modifier.weight(1f))
                    if (w.art == Entsperrart.PLATTFORM || w.art == Entsperrart.PASSKEY) {
                        TextButton({ bereich.launch { modell.entfernen(w) } }, enabled = !modell.laeuft) {
                            Text("Entfernen", color = Farbe.gefahr, style = Schrift.info)
                        }
                    }
                }
            }
        }
        Abschnitt("Passphrase als Reserve")
        Fliesstext("Die Passphrase öffnet den Chat immer – auch wenn Fingerabdruck, Gesicht oder der Passkey nicht mehr gehen. Bewahre sie gut auf.")
        AufbewahrungsHinweis()
        modell.einstellungen?.let { e ->
            Abschnitt("Automatisch sperren")
            Auswahl(Entsperrwege.SPERRZEITEN, e.sperrzeit) { s -> bereich.launch { modell.sperrzeitSetzen(s) } }
            Fliesstext("Im Hintergrund sperrt sich die App nach dieser Zeit; zum Öffnen brauchst du Fingerabdruck/Gesicht, einen Passkey oder die Passphrase.", leise = true, klein = true)
        }
        Meldungszeile(modell.meldung)
        Fehlerzeile(modell.fehler)
    }
}
