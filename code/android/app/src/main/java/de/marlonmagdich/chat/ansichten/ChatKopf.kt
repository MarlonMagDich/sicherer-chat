package de.marlonmagdich.chat.ansichten

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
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

/** Self-destruct rule of this chat (iOS sheet → full screen). */
@Composable
fun RegelBogen(modell: ChatModell, schliessen: () -> Unit) {
    val bereich = rememberCoroutineScope()
    val start = remember { modell.regel ?: modell.standardRegel ?: Regel(86_400_000u, 345_600_000u) }
    var nachAnsehen by remember { mutableStateOf(start.nachAnsehen) }
    var ungesehen by remember { mutableStateOf(start.ungesehen) }
    var fehler by remember { mutableStateOf<String?>(null) }
    BackHandler(onBack = schliessen)
    Column(Modifier.fillMaxSize().background(Farbe.hintergrund)) {
        BogenKopf("Selbstlöschung für diesen Chat", "Abbrechen", "regel-abbrechen", schliessen)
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
                nachAnsehen, tag = "regel-nach-ansehen",
            ) { nachAnsehen = it }
            Menueauswahl(
                "Ungelesen löschen nach",
                Texte.wahl(regelWahlUngesehen(), ungesehen).map { it to dauerText(it) },
                ungesehen, tag = "regel-ungesehen",
            ) { ungesehen = it }
            Knopf("Speichern", Modifier.testTag("regel-speichern")) {
                bereich.launch {
                    if (modell.regelSetzen(Regel(nachAnsehen, ungesehen))) schliessen() else fehler = "Das hat nicht geklappt."
                }
            }
            if (modell.regel != null) {
                Knopf("Standard verwenden", art = Knopfart.ZWEIT) {
                    bereich.launch { if (modell.regelSetzen(null)) schliessen() else fehler = "Das hat nicht geklappt." }
                }
            }
            Fehlerzeile(fehler)
        }
    }
}
