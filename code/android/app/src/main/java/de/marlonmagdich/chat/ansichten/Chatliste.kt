package de.marlonmagdich.chat.ansichten

import androidx.compose.runtime.DisposableEffect
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.NotificationsOff
import androidx.compose.material3.Icon
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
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
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.gestaltung.Fliesstext
import de.marlonmagdich.chat.gestaltung.Karte
import de.marlonmagdich.chat.gestaltung.Knopf
import de.marlonmagdich.chat.gestaltung.Marke
import de.marlonmagdich.chat.gestaltung.Markenton
import de.marlonmagdich.chat.gestaltung.GeruestChats
import de.marlonmagdich.chat.gestaltung.Geruestzeile
import de.marlonmagdich.chat.gestaltung.Schrift
import de.marlonmagdich.chat.gestaltung.Seite
import de.marlonmagdich.chat.gestaltung.Tokens
import de.marlonmagdich.chat.gestaltung.pulsieren
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.Listenanzeige
import de.marlonmagdich.chat.logik.Texte
import de.marlonmagdich.chat.logik.Zeit
import kotlinx.coroutines.launch
import uniffi.klient.Chatart
import uniffi.klient.Chatzeile

/** Chat overview (port of Chatliste.svelte / iOS ChatlisteAnsicht). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ChatlisteAnsicht(app: AppModell) {
    val modell = app.chatliste ?: return
    val nav = LokaleNavigation.current
    val bereich = rememberCoroutineScope()
    var aktualisiert by remember { mutableStateOf(false) }
    LaunchedEffect(modell, app.chatStand, app.kontakteStand) { modell.laden() }
    Column(Modifier.fillMaxSize()) {
        Kopfzeile("Chats") {
            TextKnopf("Neue Gruppe", Modifier.testTag("neue-gruppe")) { nav.zu(Ziel.NeueGruppe) }
        }
        PullToRefreshBox(
            isRefreshing = aktualisiert || app.wirdAbgerufen,
            onRefresh = {
                bereich.launch {
                    aktualisiert = true
                    modell.aktualisieren()
                    aktualisiert = false
                }
            },
            modifier = Modifier.weight(1f).fillMaxWidth(),
        ) {
            Box(Modifier.fillMaxSize()) {
                Seite {
                    LazyColumn(Modifier.fillMaxSize().testTag("chatliste")) {
                        when (modell.anzeige(app.wirdAbgerufen)) {
                            Listenanzeige.GERUEST -> item { GeruestChats() }
                            Listenanzeige.LEER -> item {
                                Box(Modifier.padding(Tokens.Abstand.M.dp)) {
                                    Karte {
                                        Kartentitel("Noch keine Chats")
                                        Fliesstext("Füge unter „Kontakte“ jemanden hinzu, dann kannst du hier schreiben.", leise = true)
                                        Knopf("Kontakt hinzufügen", breit = false) { nav.reiter(1) }
                                    }
                                }
                            }
                            Listenanzeige.ZEILEN -> items(modell.chats, key = { it.gruppe }) { c ->
                                // Composed rows = contacts a screenshot concerns (AE-20).
                                DisposableEffect(c.gruppe) {
                                    app.sicht.zeileSichtbar(c.gruppe, "Chatliste")
                                    onDispose { app.sicht.zeileWeg(c.gruppe) }
                                }
                                ChatZeile(c, c.gruppe in modell.stumm, laedt = app.wirdAbgerufen) { nav.zu(Ziel.Chat(c.gruppe)) }
                                HorizontalDivider(color = Farbe.rand)
                            }
                        }
                        modell.fehler?.let { f -> item { Box(Modifier.padding(Tokens.Abstand.M.dp)) { de.marlonmagdich.chat.gestaltung.Fehlerzeile(f) } } }
                    }
                }
            }
        }
    }
}

/** One line of the chat list: title, preview (a pulsing bar while [laedt]), time and state/unread badge. */
@Composable
fun ChatZeile(c: Chatzeile, stumm: Boolean = false, laedt: Boolean = false, oeffnen: () -> Unit) {
    val ungelesen = c.ungelesen > 0u
    Row(
        Modifier.fillMaxWidth().clickable(onClick = oeffnen)
            .padding(horizontal = Tokens.Abstand.M.dp, vertical = 12.dp)
            .semantics(mergeDescendants = true) {}
            .testTag("chat-${c.titel}"),
        verticalAlignment = Alignment.Top,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp),
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    c.titel, style = Schrift.text.copy(fontWeight = FontWeight.SemiBold), color = Farbe.text,
                    maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false),
                )
                if (c.art == Chatart.GRUPPE) Marke("Gruppe")
                if (stumm) {
                    Icon(
                        Icons.Outlined.NotificationsOff, contentDescription = "Stummgeschaltet", tint = Farbe.leise,
                        modifier = Modifier.size(16.dp).testTag("stumm-${c.titel}"),
                    )
                }
            }
            if (laedt) {
                Geruestzeile(
                    0.7f, Schrift.info,
                    Modifier.pulsieren().testTag("vorschau-laedt").clearAndSetSemantics { contentDescription = "Nachricht wird geladen" },
                )
            } else {
                Box(Modifier.fillMaxWidth()) {
                    // The empty line sets the height (as in Geruestzeile): emoji fonts can be higher.
                    Text("", style = Schrift.info, maxLines = 1)
                    Text(
                        Texte.vorschau(c),
                        style = Schrift.info.copy(fontWeight = if (ungelesen) FontWeight.SemiBold else FontWeight.Normal),
                        color = if (ungelesen) Farbe.text else Farbe.leise,
                        maxLines = 1, overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.matchParentSize().wrapContentHeight(unbounded = true),
                    )
                }
            }
        }
        // Lower than title and preview together, so a new badge does not make the row higher (BA-37).
        Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(2.dp)) {
            c.letzte?.let { Text(Zeit.liste(it.zeitMs), style = Schrift.info.copy(fontSize = 13.sp), color = Farbe.leise) }
            when {
                c.gestoert && !c.beendet -> Marke("Gestört", Markenton.GEFAHR)
                c.pausiert -> Marke("Pausiert")
                ungelesen -> Text(
                    if (c.ungelesen > 99u) "99+" else "${c.ungelesen}",
                    style = Schrift.info.copy(fontSize = 13.sp, fontWeight = FontWeight.Bold),
                    color = Farbe.knopfText,
                    modifier = Modifier.background(Farbe.knopf, RoundedCornerShape(50)).padding(horizontal = 7.dp, vertical = 2.dp)
                        .semantics { contentDescription = "${c.ungelesen} ungelesen" },
                )
            }
        }
    }
}
