package de.marlonmagdich.chat.ansichten

import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.CancellationException
import de.marlonmagdich.chat.logik.Verlaufsende
import de.marlonmagdich.chat.gestaltung.bewegungReduziert
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.foundation.lazy.LazyListState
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
    var absender by remember { mutableStateOf<String?>(null) }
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

    // Above the sheets below: closing one returns to the same place.
    val liste = rememberLazyListState()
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
    absender?.let { MitgliedDialog(app, k, gruppe, it) { absender = null } }
    val nachrichten = modell.anzeige
    AmEndeBleiben(liste, modell) { !app.tippende[gruppe].isNullOrEmpty() }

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
                    contentPadding = PaddingValues(
                        start = Tokens.Abstand.M.dp, top = Tokens.Abstand.M.dp, end = Tokens.Abstand.M.dp,
                        bottom = (Tokens.Abstand.M - Tokens.Abstand.S).dp,
                    ),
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
                            if (n.system) Systemzeile(n.text) else Blase(n, modell.istGruppe, modell) { absender = it }
                        }
                    }
                    // Always there: while empty it only takes the spacing the bottom padding leaves out.
                    item(key = "tippt") { Tippblase(app.tippende[gruppe].orEmpty(), modell.istGruppe, nachrichten.lastOrNull()?.id) }
                }
            }
        }
        ChatEingabe(modell, onBild = anhang.bild, onDatei = anhang.datei, onKamera = anhang.kamera)
    }
}

/** Follows the end of the history as [Verlaufsende] decides: at once on opening, then animated. */
@Composable
internal fun AmEndeBleiben(liste: LazyListState, modell: ChatModell, tippt: () -> Boolean) {
    val spiel = with(LocalDensity.current) { Verlaufsende.SPIEL.dp.roundToPx() }
    val ruhig by rememberUpdatedState(bewegungReduziert())
    LaunchedEffect(liste, modell) {
        var geoeffnet = false
        var bewegt = false
        snapshotFlow {
            // An empty chat has an end as well once somebody types in it.
            val gefuellt = modell.anzeige.isNotEmpty() || (modell.geladen && tippt())
            Verlaufslage(liste.isScrollInProgress, bisEnde(liste), modell.ende.folgt, gefuellt)
        }.collect { l ->
            // Also the first standing state after a scroll: its last step may arrive only there.
            if (l.scrollt || bewegt) modell.ende.gescrollt(l.abstand, spiel)
            bewegt = l.scrollt
            if (l.scrollt || !l.gefuellt) return@collect
            if (modell.ende.nachziehen(l.abstand)) {
                val ziel = liste.layoutInfo.totalItemsCount - 1
                try {
                    // Not `scrollToItem`: it forces a layout at once and crashes when this runs during one.
                    if (geoeffnet && !ruhig) liste.animateScrollToItem(ziel) else liste.requestScrollToItem(ziel)
                } catch (e: CancellationException) {
                    // The user took over the list; anything else ends this effect.
                    currentCoroutineContext().ensureActive()
                }
            }
            geoeffnet = true
        }
    }
}

private data class Verlaufslage(val scrollt: Boolean, val abstand: Int, val folgt: Boolean, val gefuellt: Boolean)

/** Pixels below the visible part; more than any tolerance while the last message is out of view. */
private fun bisEnde(liste: LazyListState): Int {
    if (!liste.canScrollForward) return 0
    val info = liste.layoutInfo
    val unten = info.visibleItemsInfo.lastOrNull() ?: return 0
    // The typing bubble is always the last item, empty while nobody types.
    if (unten.index < info.totalItemsCount - 2) return Int.MAX_VALUE
    return (unten.offset + unten.size + info.afterContentPadding - info.viewportEndOffset).coerceAtLeast(1)
}
