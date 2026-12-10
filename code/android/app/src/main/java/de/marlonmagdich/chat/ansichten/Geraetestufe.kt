package de.marlonmagdich.chat.ansichten

import androidx.compose.foundation.clickable
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.gestaltung.Fliesstext
import de.marlonmagdich.chat.gestaltung.Knopf
import de.marlonmagdich.chat.gestaltung.Knopfart
import de.marlonmagdich.chat.gestaltung.Marke
import de.marlonmagdich.chat.gestaltung.Markenton
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.Texte
import de.marlonmagdich.chat.logik.versuch
import kotlinx.coroutines.launch
import uniffi.klient.Geraetestufe

/** „App (geprüft)“ / „Gerät mit Warnung“ (BA-21 device confirmation); tap for the explanation. */
@Composable
fun GeraetestufeMarke(stufe: Geraetestufe) {
    var erklaerung by remember { mutableStateOf(false) }
    Marke(
        Texte.geraetestufe(stufe),
        if (stufe == Geraetestufe.APP) Markenton.GUT else Markenton.GEFAHR,
        Modifier.clickable(role = Role.Button) { erklaerung = true }.testTag("geraetestufe"),
    )
    if (erklaerung) {
        AlertDialog(
            onDismissRequest = { erklaerung = false },
            title = { Text(Texte.geraetestufe(stufe)) },
            text = {
                Text(
                    if (stufe == Geraetestufe.APP) {
                        "Alle Geräte dieses Kontakts sind echte Sicherer-Chat-Apps; der Server hat das beim Einrichten geprüft (App Attest bzw. Play Integrity)."
                    } else {
                        "Mindestens ein Gerät dieses Kontakts konnte nicht als unveränderte App bestätigt werden – etwa ein gejailbreaktes oder gerootetes Gerät. Nachrichten bleiben verschlüsselt, aber auf so einem Gerät kann die Verschlüsselung umgangen werden."
                    },
                )
            },
            confirmButton = { TextButton({ erklaerung = false }) { Text("OK", color = Farbe.text) } },
            containerColor = Farbe.flaeche,
            titleContentColor = Farbe.text,
            textContentColor = Farbe.text,
        )
    }
}

/** Notice when a known contact added a device (BA-21 T05); no pause, just information. */
@Composable
fun NeuesGeraetHinweis(app: AppModell, name: String, gruppe: String) {
    val bereich = rememberCoroutineScope()
    var weg by remember(gruppe) { mutableStateOf(false) }
    if (weg) return
    WarnKarte(Modifier.testTag("neues-geraet")) {
        Kartentitel("Neues Gerät")
        Fliesstext(
            "$name nutzt ein weiteres Gerät. Wenn ihr euch nicht sicher seid, ob es wirklich $name gehört, fragt nach oder vergleicht die Sicherheitsnummer erneut.",
            klein = true,
        )
        Knopf("Verstanden", art = Knopfart.ZWEIT, breit = false) {
            weg = true
            bereich.launch { versuch { app.klient?.neuesGeraetGesehen(gruppe) } }
        }
    }
}
