package de.marlonmagdich.chat.ansichten

import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import de.marlonmagdich.chat.dienste.Biometrie
import de.marlonmagdich.chat.dienste.QrCodeBild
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
import de.marlonmagdich.chat.gestaltung.Schrift
import de.marlonmagdich.chat.gestaltung.Titel
import de.marlonmagdich.chat.gestaltung.Tokens
import de.marlonmagdich.chat.gestaltung.formFeld
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.Entsperrwege
import de.marlonmagdich.chat.logik.Koppeln
import de.marlonmagdich.chat.logik.Zeit
import kotlinx.coroutines.launch

/** Three-page tutorial after registration. */
@Composable
fun Einfuehrung(app: AppModell) {
    val bereich = rememberCoroutineScope()
    val c = LocalContext.current
    var seite by remember { mutableIntStateOf(1) }
    var name by remember { mutableStateOf("") }
    LaunchedEffect(Unit) { name = app.klient?.let { k -> runCatching { k.benutzername() }.getOrNull() } ?: "" }
    Blatt {
        Text("Schritt $seite von 3", style = Schrift.info, color = Farbe.leise, modifier = Modifier.testTag("einfuehrung-schritt"))
        when (seite) {
            1 -> {
                Titel(if (name.isEmpty()) "Willkommen!" else "Willkommen, $name!")
                Fliesstext("Dein Konto ist fertig. In zwei kurzen Schritten zeigen wir dir, wie du Leute hinzufügst und schreibst.")
                TorHinweis()
                val k = app.klient
                if (k != null && Biometrie.verfuegbar(c)) GeraetAngebot(remember(k) { Entsperrwege(k) })
            }
            2 -> {
                Titel("Leute hinzufügen")
                Fliesstext("Öffne unten Kontakte und wähle unter „Kontakt hinzufügen“:")
                Punkt("Persönlich (QR)", "– ihr scannt gegenseitig eure QR-Codes. Am sichersten, weil ihr euch dabei seht.")
                Punkt("Per Benutzername", "– du schickst eine Anfrage, die dein Kontakt annehmen oder ablehnen kann.")
                Punkt("Per Einladungscode", "– du schickst einen Code oder Link, zum Beispiel per Nachricht.")
            }
            else -> {
                Titel("Schreiben")
                Fliesstext("Tippe in Chats auf einen Kontakt, schreib unten deine Nachricht und tippe auf den Pfeil. Bilder und Dateien schickst du über die Büroklammer.")
                Fliesstext("Mit Neue Gruppe schreibst du mit bis zu 50 Leuten.")
                Fliesstext("Nachrichten löschen sich von selbst: standardmäßig einen Tag nach dem Ansehen. Das kannst du in den Einstellungen und für jeden Chat ändern.")
                Fliesstext("Einmal-Nachrichten kann dein Kontakt nur ein einziges Mal öffnen – danach sind sie weg.")
            }
        }
        Spacer(Modifier.height(Tokens.Abstand.L.dp))
        Knopf(if (seite < 3) "Weiter" else "Los geht’s", Modifier.testTag("einfuehrung-weiter")) {
            if (seite < 3) seite += 1 else bereich.launch { app.einfuehrungFertig() }
        }
        if (seite > 1) Knopf("Zurück", art = Knopfart.ZWEIT) { seite -= 1 }
    }
}

/** Offer to unlock with biometrics (recommended) right after registration (AE-17: scan at setup). */
@Composable
fun GeraetAngebot(modell: Entsperrwege) {
    val bereich = rememberCoroutineScope()
    val a = LocalContext.current as? FragmentActivity
    LaunchedEffect(modell) { modell.laden() }
    Karte {
        Text("Mit Fingerabdruck/Gesicht entsperren", style = Schrift.kartentitel, color = Farbe.text)
        Fliesstext(
            "Empfohlen: Der Schlüssel bleibt im Sicherheitschip (StrongBox) bzw. im geschützten Schlüsselspeicher dieses Telefons – nicht synchronisiert und in keinem Backup. Die Passphrase bleibt deine Reserve.",
            leise = true, klein = true,
        )
        if (modell.mitGeraet) {
            Marke("Eingerichtet", Markenton.GUT)
        } else {
            Knopf("Fingerabdruck/Gesicht einrichten", Modifier.testTag("geraet-einrichten"), laeuft = modell.laeuft) {
                bereich.launch { modell.geraetEinrichten { a?.let { Biometrie.freigeben(it) } ?: "" } }
            }
        }
        Fehlerzeile(modell.fehler)
    }
}

/** New device: link to an existing account. */
@Composable
fun KoppelnAnsicht(app: AppModell, modell: Koppeln) {
    val bereich = rememberCoroutineScope()
    DisposableEffect(modell) {
        modell.starten()
        onDispose { modell.abbrechen() }
    }
    Blatt {
        Titel("Mit bestehendem Konto verbinden")
        when (modell.phase) {
            Koppeln.Phase.CODE -> {
                Fliesstext("Öffne Sicherer Chat auf einem Gerät, das schon angemeldet ist, gehe zu Einstellungen → Geräte → „Gerät hinzufügen“ und scanne diesen Code.")
                val qr = modell.qr
                if (qr != null) {
                    QrCodeBild(qr, "Code zum Verbinden dieses Geräts", Modifier.align(androidx.compose.ui.Alignment.CenterHorizontally))
                    val bis = modell.gueltigBisMs?.let { Zeit.uhr(it.toULong()) } ?: ""
                    Fliesstext("Warte auf dein anderes Gerät … Der Code gilt bis $bis Uhr und nur einmal.", leise = true)
                } else if (modell.fehler == null) {
                    Fliesstext("Code wird erstellt …", leise = true)
                }
            }
            Koppeln.Phase.ABGELAUFEN -> {
                Fliesstext("Der Code ist nicht mehr gültig.")
                Knopf("Neuen Code anzeigen") { modell.starten() }
            }
            Koppeln.Phase.PASSPHRASE -> {
                Fliesstext("Dein anderes Gerät hat den Code gescannt. Lege jetzt eine Passphrase für dieses Gerät fest.")
                Feld(
                    "Passphrase", modell.passphrase, { modell.passphrase = it },
                    info = modell.staerkeText,
                    infoFarbe = if ((modell.staerke?.stufe?.toInt() ?: 0) >= 2) Farbe.gut else Farbe.leise,
                    geheim = true, verdeckt = true, tag = "passphrase-neu",
                )
                Feld(
                    "Passphrase wiederholen", modell.wiederholung, { modell.wiederholung = it },
                    info = if (modell.stimmtNichtUeberein) "Die Passphrasen stimmen nicht überein." else null,
                    infoFarbe = Farbe.gefahr, ungueltig = modell.stimmtNichtUeberein,
                    geheim = true, verdeckt = true, tag = "passphrase-wiederholen",
                )
                Column(
                    Modifier.fillMaxWidth().border(1.dp, Farbe.gefahr, formFeld).padding(horizontal = 14.4.dp, vertical = 12.dp),
                    verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp),
                ) {
                    Fliesstext("Die Passphrase schützt nur dieses Gerät und verlässt es nie. Sie darf sich von der auf deinen anderen Geräten unterscheiden.")
                    Haken("Verstanden, ich bewahre die Passphrase sicher auf.", modell.verstanden) { modell.verstanden = it }
                }
                AufbewahrungsHinweis()
                Knopf(
                    if (modell.laeuft) "Wird verbunden …" else "Gerät verbinden",
                    aktiv = modell.abschliessenMoeglich, laeuft = modell.laeuft,
                ) { bereich.launch { if (modell.abschliessen()) app.entsperrt() } }
            }
        }
        Fehlerzeile(modell.fehler)
        Knopf("Zurück", art = Knopfart.ZWEIT, aktiv = !modell.laeuft) {
            modell.abbrechen()
            app.zu(AppModell.Phase.Willkommen)
        }
    }
}
