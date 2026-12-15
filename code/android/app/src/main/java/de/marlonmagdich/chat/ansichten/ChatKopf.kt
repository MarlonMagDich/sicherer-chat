package de.marlonmagdich.chat.ansichten

import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.ui.Alignment
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import de.marlonmagdich.chat.gestaltung.Schrift
import de.marlonmagdich.chat.logik.Chatwarnung
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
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
import androidx.compose.ui.unit.dp
import de.marlonmagdich.chat.gestaltung.Blatt
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.gestaltung.Fehlerzeile
import de.marlonmagdich.chat.gestaltung.Fliesstext
import de.marlonmagdich.chat.gestaltung.Knopf
import de.marlonmagdich.chat.gestaltung.Knopfart
import de.marlonmagdich.chat.gestaltung.Tokens
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.ChatModell
import de.marlonmagdich.chat.logik.Texte
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.klient.Regel
import uniffi.klient.dauerText
import uniffi.klient.regelWahlNachAnsehen
import uniffi.klient.regelWahlUngesehen

@Composable
fun ChatWarnungen(app: AppModell, modell: ChatModell) {
    val bereich = rememberCoroutineScope()
    Column(verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp)) {
        if (modell.schluesselGeaendert) {
            WarnKarte {
                Kartentitel("Schlüssel geändert")
                Fliesstext("Die Schlüssel von ${modell.titel} haben sich geändert. Der Chat ist pausiert, bis du die Änderung bestätigst. Vergleiche danach am besten die Sicherheitsnummer erneut.")
                Knopf("Bestätigen") { bereich.launch { modell.schluesselBestaetigen() } }
            }
        }
        modell.kontakt?.let { k -> if (k.neuesGeraet) NeuesGeraetHinweis(app, k.name, k.gruppe) }
        if (modell.gestoert) {
            WarnKarte {
                Kartentitel(if (modell.istGruppe) "Gruppe gestört" else "Chat gestört")
                Fliesstext(
                    if (modell.istGruppe) {
                        "Diese Gruppe ist gestört: Ein Mitglied hat einen ungültigen Schlüsselwechsel gesendet. Lege eine neue Gruppe ohne dieses Mitglied an."
                    } else {
                        "Dieser Chat ist gestört: Ein Gerät in diesem Chat hat einen ungültigen Schlüsselwechsel gesendet. Lösche den Kontakt und füge ihn neu hinzu, wenn du ihm weiter vertraust."
                    },
                )
            }
        }
    }
}

/** Compact banner at the chat top listing every warning (AE-20); „i“ shows the details. */
@Composable
fun WarnBanner(warnungen: List<Chatwarnung>) {
    if (warnungen.isEmpty()) return
    var detail by remember { mutableStateOf<Chatwarnung?>(null) }
    Column(Modifier.fillMaxWidth().background(Farbe.gefahr.copy(alpha = 0.12f)).padding(start = Tokens.Abstand.M.dp).testTag("warnbanner")) {
        warnungen.forEach { w ->
            Row(Modifier.fillMaxWidth().testTag("warnung-${w.id}"), verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Filled.Warning, null, Modifier.size(18.dp), tint = Farbe.gefahr)
                Text(
                    w.titel,
                    style = Schrift.info.copy(fontSize = 13.sp, fontWeight = FontWeight.SemiBold),
                    color = Farbe.text,
                    modifier = Modifier.weight(1f).padding(start = Tokens.Abstand.S.dp),
                )
                IconButton({ detail = w }, Modifier.size(Tokens.TIPPFLAECHE.dp).testTag("warnung-info-${w.id}")) {
                    Icon(Icons.Outlined.Info, "Details: ${w.titel}", tint = Farbe.text)
                }
            }
        }
    }
    detail?.let { d ->
        AlertDialog(
            onDismissRequest = { detail = null },
            title = { Text(d.titel) },
            text = { Text(d.text) },
            confirmButton = { TextButton({ detail = null }) { Text("OK", color = Farbe.text) } },
            containerColor = Farbe.flaeche,
            titleContentColor = Farbe.text,
            textContentColor = Farbe.text,
        )
    }
}

/** Self-destruct rule of this chat (iOS sheet → full screen). */
@Composable
fun RegelBogen(modell: ChatModell, schliessen: () -> Unit) {
    val bereich = rememberCoroutineScope()
    val start = remember { modell.regel ?: modell.standardRegel ?: Regel(86_400_000u, 345_600_000u) }
    var nachAnsehen by remember { mutableStateOf(start.nachAnsehen) }
    var ungesehen by remember { mutableStateOf(start.ungesehen) }
    var fehler by remember { mutableStateOf<String?>(null) }
    var speichert by remember { mutableStateOf(false) }
    var gespeichert by remember { mutableStateOf(false) }
    var nachfrage by remember { mutableStateOf(false) }
    val geaendert = !gespeichert && (nachAnsehen != start.nachAnsehen || ungesehen != start.ungesehen)

    // AE-20: spinner while saving, „Gespeichert“ briefly, then close.
    fun speichern(r: Regel?) {
        bereich.launch {
            speichert = true
            fehler = null
            val ok = modell.regelSetzen(r)
            speichert = false
            if (!ok) {
                fehler = "Das hat nicht geklappt."
                return@launch
            }
            gespeichert = true
            delay(900)
            schliessen()
        }
    }

    // Back to the chat with unsaved changes: ask instead of closing (AE-20).
    val abbrechen = {
        when {
            speichert -> Unit
            geaendert -> nachfrage = true
            else -> schliessen()
        }
    }
    BackHandler(onBack = abbrechen)
    if (nachfrage) {
        AlertDialog(
            onDismissRequest = { nachfrage = false },
            title = { Text("Ungespeicherte Änderungen – speichern oder verwerfen?") },
            confirmButton = {
                TextButton({ nachfrage = false; speichern(Regel(nachAnsehen, ungesehen)) }, Modifier.testTag("nachfrage-speichern")) {
                    Text("Speichern", color = Farbe.text)
                }
            },
            dismissButton = {
                TextButton({ nachfrage = false; schliessen() }, Modifier.testTag("nachfrage-verwerfen")) {
                    Text("Verwerfen", color = Farbe.gefahr)
                }
            },
            containerColor = Farbe.flaeche,
            titleContentColor = Farbe.text,
        )
    }
    Column(Modifier.fillMaxSize().background(Farbe.hintergrund)) {
        BogenKopf("Selbstlöschung für diesen Chat", "Abbrechen", "regel-abbrechen", abbrechen)
        Blatt {
            Fliesstext(
                if (modell.istGruppe) {
                    "Gilt für alle Mitglieder und wird verschlüsselt an die Gruppe übertragen."
                } else {
                    "Gilt für euch beide und wird verschlüsselt an ${modell.titel.ifEmpty { "deinen Kontakt" }} übertragen."
                },
                leise = true, klein = true,
            )
            Menueauswahl(
                "Nach dem Lesen löschen nach",
                Texte.wahl(regelWahlNachAnsehen(), nachAnsehen).map { it to dauerText(it) },
                nachAnsehen, tag = "regel-nach-ansehen", aktiv = !speichert && !gespeichert,
            ) { nachAnsehen = it }
            Menueauswahl(
                "Ungelesen löschen nach",
                Texte.wahl(regelWahlUngesehen(), ungesehen).map { it to dauerText(it) },
                ungesehen, tag = "regel-ungesehen", aktiv = !speichert && !gespeichert,
            ) { ungesehen = it }
            Knopf(
                if (speichert) "Wird gespeichert …" else "Speichern", Modifier.testTag("regel-speichern"),
                aktiv = !speichert && !gespeichert, laeuft = speichert,
            ) { speichern(Regel(nachAnsehen, ungesehen)) }
            if (gespeichert) {
                Fliesstext("✓ Gespeichert", Modifier.testTag("regel-gespeichert"), farbe = Farbe.gut)
            }
            if (modell.regel != null) {
                Knopf("Standard verwenden", art = Knopfart.ZWEIT, aktiv = !speichert && !gespeichert) { speichern(null) }
            }
            Fehlerzeile(fehler)
        }
    }
}
