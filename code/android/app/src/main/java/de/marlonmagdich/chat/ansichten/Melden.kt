package de.marlonmagdich.chat.ansichten

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CheckboxDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import de.marlonmagdich.chat.gestaltung.Blatt
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.gestaltung.Feld
import de.marlonmagdich.chat.gestaltung.Fehlerzeile
import de.marlonmagdich.chat.gestaltung.Fliesstext
import de.marlonmagdich.chat.gestaltung.Karte
import de.marlonmagdich.chat.gestaltung.Knopf
import de.marlonmagdich.chat.gestaltung.Knopfart
import de.marlonmagdich.chat.gestaltung.Geruest
import de.marlonmagdich.chat.gestaltung.Schrift
import de.marlonmagdich.chat.gestaltung.Titel
import de.marlonmagdich.chat.gestaltung.Tokens
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.Geruestart
import de.marlonmagdich.chat.logik.MeldenModell
import de.marlonmagdich.chat.logik.Zeit
import kotlinx.coroutines.launch
import uniffi.klient.Klient
import uniffi.klient.meldegruende
import uniffi.klient.meldegrundText

/** Report (port of Melden.svelte). */
@Composable
fun MeldenAnsicht(app: AppModell, k: Klient, gruppe: String) {
    val modell = remember(k, gruppe) { MeldenModell(k, gruppe) }
    val nav = LokaleNavigation.current
    val bereich = rememberCoroutineScope()
    var danke by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(modell) { modell.laden() }
    val titel = if (modell.istKontakt) "${modell.titel} melden" else "Gruppe melden"
    Column(Modifier.fillMaxSize()) {
        Kopfzeile("Melden")
        Box(Modifier.weight(1f).fillMaxWidth()) {
            Blatt(Modifier.testTag("melden-ansicht")) {
                Titel(titel)
                val d = danke
                if (d != null) {
                    Fliesstext(d, farbe = Farbe.gut)
                    Knopf("Fertig") { nav.zurueck() }
                    return@Blatt
                }
                Karte {
                    Fliesstext(
                        "Die ausgewählten Nachrichten werden auf diesem Gerät verschlüsselt und an den Betreiber geschickt. Nur der Betreiber kann die Meldung lesen; ${if (modell.istKontakt) modell.titel else "die Gruppe"} erfährt nichts davon. Bilder und Dateien werden nur mit Namen gemeldet, nicht mit Inhalt.",
                        klein = true,
                    )
                }
                Kartentitel("Nachrichten auswählen")
                if (!modell.geladen) Geruest(Geruestart.ZEILEN)
                if (modell.geladen && modell.empfangen.isEmpty()) {
                    Fliesstext("In diesem Chat gibt es keine empfangenen Nachrichten, die du melden könntest.", leise = true)
                }
                Column {
                    modell.empfangen.forEach { n ->
                        val an = n.id in modell.gewaehlt
                        Row(
                            Modifier.fillMaxWidth().toggleable(an, role = Role.Checkbox) { modell.umschalten(n.id) }.padding(vertical = 4.dp),
                            verticalAlignment = Alignment.Top,
                            horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp),
                        ) {
                            Checkbox(
                                checked = an, onCheckedChange = null,
                                colors = CheckboxDefaults.colors(checkedColor = Farbe.akzent, checkmarkColor = Farbe.knopfText, uncheckedColor = Farbe.feldRand),
                            )
                            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                Text(
                                    "${if (modell.istKontakt) modell.titel else n.absender ?: "Unbekannt"} · ${Zeit.melde(n.zeitMs)}",
                                    style = Schrift.info.copy(fontSize = 13.sp), color = Farbe.leise,
                                )
                                Text(
                                    n.datei?.let { "Datei: ${it.name}" + if (n.text.isEmpty()) "" else " – ${n.text}" } ?: n.text,
                                    style = Schrift.text, color = Farbe.text, maxLines = 3, overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                    }
                }
                Fliesstext(modell.zaehler, leise = true, klein = true)
                Menueauswahl("Grund", meldegruende().map { it to meldegrundText(it) }, modell.grund, tag = "grund") { modell.grund = it }
                Feld("Anmerkung (freiwillig)", modell.kommentar, { modell.kommentar = it.take(1000) }, einzeilig = false, tag = "anmerkung")
                if (modell.istKontakt) {
                    Schalter("${modell.titel} außerdem blockieren", modell.auchBlockieren, "auch-blockieren") { modell.auchBlockieren = it }
                }
                Fehlerzeile(modell.fehler)
                Knopf(
                    if (modell.laeuft) "Wird gesendet …" else "Meldung senden", Modifier.testTag("meldung-senden"),
                    art = Knopfart.GEFAHR, aktiv = modell.empfangen.isNotEmpty(), laeuft = modell.laeuft,
                ) { bereich.launch { danke = modell.senden() } }
                Knopf("Abbrechen", art = Knopfart.ZWEIT) { nav.zurueck() }
            }
        }
    }
}
