package de.marlonmagdich.chat.ansichten

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.gestaltung.Geruest
import de.marlonmagdich.chat.gestaltung.Schrift
import de.marlonmagdich.chat.gestaltung.Seite
import de.marlonmagdich.chat.gestaltung.Tokens
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.ChatModell
import de.marlonmagdich.chat.logik.Geruestart
import de.marlonmagdich.chat.logik.Texte
import de.marlonmagdich.chat.logik.Zeit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import uniffi.klient.Klient

/** One chat (port of Chat.svelte) incl. attachments, self-destruct rule and one-time messages. */
@Composable
fun ChatAnsicht(app: AppModell, k: Klient, gruppe: String) {
    val modell = remember(k, gruppe) { ChatModell(k, gruppe) }
    val nav = LokaleNavigation.current
    val bereich = rememberCoroutineScope()
    var regelOffen by remember { mutableStateOf(false) }
    val stand = app.chatStaende[gruppe] ?: 0
    val startStand = remember(gruppe) { stand }
    LaunchedEffect(modell) { modell.abholen() }
    LaunchedEffect(stand) { if (stand != startStand) modell.laden() }
    // A screenshot here concerns this chat only (AE-20).
    DisposableEffect(gruppe, modell.titel) {
        app.sicht.chatOffen(gruppe, modell.titel, modell.istGruppe)
        onDispose { app.sicht.chatZu(gruppe) }
    }
    // Leaving the screen while a one-time message is open closes (deletes) it, as on iOS.
    DisposableEffect(modell) {
        onDispose { if (modell.offen != null) CoroutineScope(Dispatchers.Main).launch { modell.einmalSchliessen() } }
    }

    val offen = modell.offen
    if (offen != null) {
        EinmalAnsicht(offen.second) { bereich.launch { modell.einmalSchliessen() } }
        return
    }
    if (regelOffen) {
        RegelBogen(modell) { regelOffen = false }
        return
    }

    val anhang = rememberAnhangWahl(modell)
    // AE-21: picked attachments are checked in the preview before sending.
    if (modell.auswahl != null) {
        AnhangVorschau(modell)
        return
    }
    val liste = rememberLazyListState()
    val nachrichten = modell.anzeige
    val letzte = nachrichten.lastOrNull()?.id
    LaunchedEffect(letzte) {
        if (letzte != null) liste.animateScrollToItem(nachrichten.lastIndex)
    }

    Column(Modifier.fillMaxSize().background(Farbe.hintergrund)) {
        Kopfzeile(modell.titel, untertitel = Texte.tippt(app.tippende[gruppe].orEmpty(), modell.istGruppe)) {
            if (modell.istGruppe) {
                TextKnopf("Gruppeninfo", Modifier.testTag("gruppeninfo")) { nav.zu(Ziel.Gruppe(gruppe)) }
            } else {
                IconButton({ nav.zu(Ziel.Kontakt(gruppe)) }, Modifier.testTag("kontakt-info")) {
                    Icon(Icons.Outlined.Info, contentDescription = "Kontakt", tint = Farbe.akzent)
                }
            }
        }
        // Löschdauer of this chat; the gear opens the setting (AE-20).
        Row(
            Modifier.fillMaxWidth().background(Farbe.kopf).clickable { regelOffen = true }
                .padding(vertical = 10.dp, horizontal = Tokens.Abstand.M.dp).testTag("regel")
                .semantics(mergeDescendants = true) { contentDescription = "${modell.regelKnopf}, Einstellung öffnen" },
            horizontalArrangement = Arrangement.Center,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            // weight(fill = false): long rules wrap instead of pushing the text off screen.
            Text(
                modell.regelKnopf, Modifier.weight(1f, fill = false),
                style = Schrift.info.copy(fontSize = 13.sp), color = Farbe.leise, textAlign = TextAlign.Center,
            )
            Icon(Icons.Outlined.Settings, null, Modifier.padding(start = 6.dp).size(16.dp).testTag("regel-zahnrad"), tint = Farbe.leise)
        }
        // AE-20: all warnings at the chat top (they no longer scroll away with the messages).
        WarnBanner(modell.warnungen)
        Box(Modifier.fillMaxWidth().background(Farbe.kopf).padding(horizontal = Tokens.Abstand.M.dp)) {
            ChatWarnungen(app, modell)
        }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            Seite {
                LazyColumn(
                    Modifier.fillMaxSize().testTag("nachrichten"),
                    state = liste,
                    contentPadding = PaddingValues(Tokens.Abstand.M.dp),
                    verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp),
                ) {
                    if (nachrichten.isEmpty() && !modell.geladen) item(key = "geruest") { Geruest(Geruestart.BLASEN) }
                    if (nachrichten.isEmpty() && modell.geladen) {
                        item(key = "leer") {
                            Text(
                                "Noch keine Nachrichten. Schreib die erste.", style = Schrift.text, color = Farbe.leise,
                                textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth().padding(top = Tokens.Abstand.XL.dp),
                            )
                        }
                    }
                    itemsIndexed(nachrichten, key = { _, n -> n.id }) { i, n ->
                        Column(verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp)) {
                            val trenner = Zeit.trenner(n.zeitMs)
                            if (i == 0 || Zeit.trenner(nachrichten[i - 1].zeitMs) != trenner) {
                                Text(
                                    trenner, style = Schrift.info.copy(fontSize = 13.sp, fontWeight = FontWeight.SemiBold),
                                    color = Farbe.leise, textAlign = TextAlign.Center,
                                    modifier = Modifier.fillMaxWidth().padding(vertical = Tokens.Abstand.XS.dp),
                                )
                            }
                            if (n.system) Systemzeile(n.text) else Blase(n, modell.istGruppe, modell)
                        }
                    }
                }
            }
        }
        ChatEingabe(modell, onBild = anhang.bild, onDatei = anhang.datei, onKamera = anhang.kamera)
    }
}
