package de.marlonmagdich.chat.ansichten

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.ChatBubbleOutline
import androidx.compose.material.icons.outlined.People
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.gestaltung.Schrift
import de.marlonmagdich.chat.gestaltung.Tokens
import de.marlonmagdich.chat.logik.AppModell
import uniffi.klient.Klient

/** Navigation targets inside the tabs (same as the iOS app). */
sealed interface Ziel {
    data class Chat(val gruppe: String) : Ziel
    data class Gruppe(val gruppe: String) : Ziel
    data object NeueGruppe : Ziel
    data class MitgliederHinzufuegen(val gruppe: String) : Ziel
    data class Kontakt(val gruppe: String) : Ziel
    data class Sicherheitsnummer(val gruppe: String, val name: String) : Ziel
    data object KontaktQr : Ziel
    data object KontaktName : Ziel
    /** [code]: filled in from an invite link (FE-15). */
    data class KontaktCode(val code: String = "") : Ziel
    data object Anfragen : Ziel
    data object Geraete : Ziel
    data object Entsperren : Ziel
    data object Sicherheit : Ziel
    data object Notfall : Ziel
    data class Melden(val gruppe: String) : Ziel
    data object Verbindungsprobleme : Ziel
    data object Benachrichtigungen : Ziel
}

/** Back stack of the current tab plus tab switching; screens get it via [LokaleNavigation]. */
class Navigation(private val stapel: List<SnapshotStateList<Ziel>>, private val reiterSetzen: (Int) -> Unit, private val reiter: () -> Int) {
    private val aktuell get() = stapel[reiter()]
    fun zu(z: Ziel) {
        aktuell.add(z)
    }
    fun zurueck() {
        if (aktuell.isNotEmpty()) aktuell.removeAt(aktuell.lastIndex)
    }
    /** Back to the tab root (e.g. after leaving a group). */
    fun wurzel() {
        aktuell.clear()
    }
    fun reiter(i: Int) {
        reiterSetzen(i)
    }
    val kannZurueck: Boolean get() = aktuell.isNotEmpty()
}

val LokaleNavigation = staticCompositionLocalOf<Navigation> { error("keine Navigation") }

/**
 * Screen header: back arrow (when the stack is not empty), title, optional actions on the right.
 * Every tab screen starts with it (Android has no SwiftUI navigation bar).
 */
@Composable
fun Kopfzeile(titel: String, modifier: Modifier = Modifier, untertitel: String? = null, aktionen: @Composable RowScope.() -> Unit = {}) {
    val nav = LokaleNavigation.current
    Column(modifier.fillMaxWidth().background(Farbe.hintergrund)) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (nav.kannZurueck) {
                IconButton({ nav.zurueck() }, Modifier.testTag("zurueck")) {
                    Icon(Icons.AutoMirrored.Outlined.ArrowBack, contentDescription = "Zurück", tint = Farbe.text)
                }
            } else {
                Box(Modifier.padding(start = Tokens.Abstand.M.dp - 4.dp))
            }
            Column(Modifier.weight(1f)) {
                Text(
                    titel, style = Schrift.kartentitel, color = Farbe.text, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.testTag("kopf-titel"),
                )
                if (untertitel != null) {
                    Text(
                        untertitel, style = Schrift.info.copy(fontSize = 13.sp, lineHeight = 16.sp), color = Farbe.leise,
                        maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.testTag("kopf-untertitel"),
                    )
                }
            }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(2.dp), content = aktionen)
        }
        HorizontalDivider(color = Farbe.rand)
    }
}

/** Unlocked app: Chats, Kontakte, Einstellungen, each with its own back stack. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun Hauptansicht(app: AppModell) {
    val k = app.klient ?: return
    var reiter by rememberSaveable { mutableIntStateOf(0) }
    val stapel = remember { List(3) { mutableStateListOf<Ziel>() } }
    val nav = remember { Navigation(stapel, { reiter = it }, { reiter }) }
    val link = app.links.kontakt
    LaunchedEffect(link) {
        val code = app.links.kontaktNehmen() ?: return@LaunchedEffect
        stapel[1].clear()
        stapel[1].add(Ziel.KontaktCode(code))
        reiter = 1
    }
    BackHandler(enabled = stapel[reiter].isNotEmpty()) { nav.zurueck() }
    CompositionLocalProvider(LokaleNavigation provides nav) {
        Column(Modifier.fillMaxSize().background(Farbe.hintergrund)) {
            Box(Modifier.weight(1f).fillMaxWidth()) {
                val ziel = stapel[reiter].lastOrNull()
                if (ziel != null) {
                    ZielAnsicht(app, k, ziel)
                } else {
                    when (reiter) {
                        0 -> ChatlisteAnsicht(app)
                        1 -> KontakteAnsicht(app, k)
                        else -> EinstellungenAnsicht(app, k)
                    }
                }
            }
            // The root pads for the keyboard (safeDrawing); hide the tab bar while typing so the
            // composer sits directly above the keyboard instead of above the tab bar (small phones).
            if (!WindowInsets.isImeVisible) HorizontalDivider(color = Farbe.rand)
            if (!WindowInsets.isImeVisible) NavigationBar(containerColor = Farbe.hintergrund, tonalElevation = 0.dp) {
                val farben = NavigationBarItemDefaults.colors(
                    selectedIconColor = Farbe.text, selectedTextColor = Farbe.text, indicatorColor = Farbe.rand,
                    unselectedIconColor = Farbe.leise, unselectedTextColor = Farbe.leise,
                )
                listOf(
                    Triple("Chats", Icons.Outlined.ChatBubbleOutline, "reiter-chats"),
                    Triple("Kontakte", Icons.Outlined.People, "reiter-kontakte"),
                    Triple("Einstellungen", Icons.Outlined.Settings, "reiter-einstellungen"),
                ).forEachIndexed { i, (text, symbol, tag) ->
                    NavigationBarItem(
                        selected = reiter == i,
                        onClick = { if (reiter == i) stapel[i].clear() else reiter = i },
                        icon = { Icon(symbol, contentDescription = null) },
                        label = { Text(text, style = Schrift.info) },
                        colors = farben,
                        modifier = Modifier.testTag(tag),
                    )
                }
            }
        }
    }
}

/** Screen for a navigation target. */
@Composable
fun ZielAnsicht(app: AppModell, k: Klient, ziel: Ziel) {
    when (ziel) {
        is Ziel.Chat -> ChatAnsicht(app, k, ziel.gruppe)
        is Ziel.Gruppe -> GruppeInfoAnsicht(app, k, ziel.gruppe)
        Ziel.NeueGruppe -> GruppeNeuAnsicht(app, k)
        is Ziel.MitgliederHinzufuegen -> MitgliederHinzufuegen(app, k, ziel.gruppe)
        is Ziel.Kontakt -> KontaktDetail(app, k, ziel.gruppe)
        is Ziel.Sicherheitsnummer -> SicherheitsnummerAnsicht(app, k, ziel.gruppe, ziel.name)
        Ziel.KontaktQr -> KontaktQrAnsicht(app, k)
        Ziel.KontaktName -> KontaktNameAnsicht(app, k)
        is Ziel.KontaktCode -> KontaktCodeAnsicht(app, k, ziel.code)
        Ziel.Anfragen -> AnfragenAnsicht(app, k)
        Ziel.Geraete -> GeraeteAnsicht(app, k)
        Ziel.Entsperren -> {
            Column(Modifier.fillMaxSize()) {
                Kopfzeile("Entsperren")
                EntsperrEinstellungen(remember(k) { de.marlonmagdich.chat.logik.Entsperrwege(k) })
            }
        }
        Ziel.Sicherheit -> SicherheitAnsicht(app, k)
        Ziel.Notfall -> NotfallAnsicht(app, k)
        is Ziel.Melden -> MeldenAnsicht(app, k, ziel.gruppe)
        Ziel.Benachrichtigungen -> BenachrichtigungenAnsicht(app)
        Ziel.Verbindungsprobleme -> {
            Column(Modifier.fillMaxSize()) {
                Kopfzeile(uniffi.klient.torTexte().fehlerTitel)
                VerbindungsproblemeAnsicht(app)
            }
        }
    }
}
