package de.marlonmagdich.chat.ansichten

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Shield
import androidx.compose.material.icons.outlined.WifiOff
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import de.marlonmagdich.chat.gestaltung.Abschnitt
import de.marlonmagdich.chat.gestaltung.Blatt
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.gestaltung.Fliesstext
import de.marlonmagdich.chat.gestaltung.Karte
import de.marlonmagdich.chat.gestaltung.Knopf
import de.marlonmagdich.chat.gestaltung.Knopfart
import de.marlonmagdich.chat.gestaltung.Schrift
import de.marlonmagdich.chat.gestaltung.Seite
import de.marlonmagdich.chat.gestaltung.Titel
import de.marlonmagdich.chat.gestaltung.Tokens
import de.marlonmagdich.chat.gestaltung.Warnkasten
import de.marlonmagdich.chat.logik.Adressen
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.TorAnzeige
import kotlinx.coroutines.launch
import uniffi.klient.TorPhase
import uniffi.klient.TorStatus
import uniffi.klient.torTexte

/** Bold lead-in + text (list item of „Gut zu wissen“). */
@Composable
fun Punkt(titel: String, text: String) {
    Text(
        buildAnnotatedString {
            withStyle(SpanStyle(fontWeight = FontWeight.Bold)) { append("$titel ") }
            append(text)
        },
        style = Schrift.text,
        color = Farbe.text,
    )
}

/** Link in the page text colour, underlined (like the web `a`). */
@Composable
fun Verweis(text: String, url: String) {
    val uri = LocalUriHandler.current
    Text(
        text,
        style = Schrift.info.copy(textDecoration = TextDecoration.Underline),
        color = Farbe.text,
        modifier = Modifier.clickable(role = Role.Button) { uri.openUri(url) }.padding(vertical = 6.dp),
    )
}

/** Welcome screen of a device without an account. */
@Composable
fun Willkommen(app: AppModell) {
    Blatt {
        Titel("mmd. chat", Modifier.testTag("willkommen"))
        Fliesstext("Ende-zu-Ende- und quantensicher verschlüsselter Chat mit deinen Kontakten.", leise = true)
        app.hinweis?.let { Warnkasten(it) }
        if (app.links.konto != null) {
            Fliesstext("Dein Einladungscode ist gemerkt. Tippe auf „Konto erstellen“, er ist dort schon eingetragen.", Modifier.testTag("link-gemerkt"))
        }
        if (app.links.kontakt != null) {
            Fliesstext("Die Einladung deines Kontakts ist gemerkt. Du kannst sie einlösen, sobald dein Konto eingerichtet ist.", Modifier.testTag("link-gemerkt"))
        }
        Spacer(Modifier.height(Tokens.Abstand.L.dp))
        Knopf("Konto erstellen", Modifier.testTag("konto-erstellen")) { app.zu(AppModell.Phase.Registrieren) }
        Knopf("Mit bestehendem Konto verbinden", art = Knopfart.ZWEIT) { app.zu(AppModell.Phase.Koppeln) }
        Fliesstext("Für ein neues Konto brauchst du einen Einladungscode von jemandem, der den Chat schon nutzt.", leise = true, klein = true)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp), verticalArrangement = Arrangement.Center) {
            Verweis("Datenschutz", Adressen.DATENSCHUTZ)
            Text("·", color = Farbe.leise, modifier = Modifier.padding(vertical = 6.dp))
            Verweis("Impressum", Adressen.IMPRESSUM)
            Text("·", color = Farbe.leise, modifier = Modifier.padding(vertical = 6.dp))
            Verweis("Nutzungsbedingungen", Adressen.NUTZUNGSBEDINGUNGEN)
        }
    }
}

/** Tor bootstrap progress: bar plus phase text (D-34: every loading spot shows progress). */
@Composable
fun TorFortschritt(status: TorStatus, modifier: Modifier = Modifier) {
    Column(
        modifier.fillMaxWidth().testTag("tor-fortschritt").semantics(mergeDescendants = true) { contentDescription = status.text },
        verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.XS.dp),
    ) {
        LinearProgressIndicator(
            progress = { status.prozent.toFloat() / 100f },
            modifier = Modifier.fillMaxWidth(),
            color = Farbe.akzent,
            trackColor = Farbe.rand,
        )
        Fliesstext(status.text, leise = true, klein = true)
    }
}

/** Start screen while the core opens: Tor is starting with progress and phase text. */
@Composable
fun TorStartAnsicht(app: AppModell) {
    val t = remember { torTexte() }
    Seite {
        Column(
            Modifier.fillMaxSize().padding(Tokens.Abstand.L.dp),
            verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.M.dp, Alignment.CenterVertically),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Icon(Icons.Outlined.Shield, contentDescription = null, tint = Farbe.akzent, modifier = Modifier.size(44.dp))
            Text(t.startTitel, style = Schrift.kartentitel, color = Farbe.text, textAlign = TextAlign.Center)
            val s = app.tor
            if (s != null && s.phase != TorPhase.AUS) TorFortschritt(s) else CircularProgressIndicator(color = Farbe.text)
            Text(t.hinweis, style = Schrift.info, color = Farbe.leise, textAlign = TextAlign.Center)
        }
    }
}

/** Thin bar above every screen while Tor bootstraps, so waiting is never silent (D-34). */
@Composable
fun TorLeiste(status: TorStatus) {
    Box(Modifier.fillMaxWidth().background(Farbe.kopf).padding(horizontal = Tokens.Abstand.M.dp, vertical = Tokens.Abstand.S.dp)) {
        TorFortschritt(status)
    }
}

/** „Die App verbindet sich über Tor …“ in the usage notes and the intro (AE-17). */
@Composable
fun TorHinweis() {
    Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp), modifier = Modifier.testTag("tor-hinweis")) {
        Icon(Icons.Outlined.Shield, contentDescription = null, tint = Farbe.text, modifier = Modifier.size(20.dp).padding(top = 2.dp))
        Fliesstext(remember { torTexte().hinweis })
    }
}

/**
 * „Verbindungsprobleme“ (D-34): Tor failed or timed out. German help, status details and
 * „Erneut versuchen“; there is no way around Tor. As a sheet after a failure and in settings.
 */
@Composable
fun VerbindungsproblemeAnsicht(app: AppModell, schliessen: (() -> Unit)? = null) {
    val t = remember { torTexte() }
    val bereich = rememberCoroutineScope()
    var detailsOffen by remember { mutableStateOf(false) }
    Blatt {
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Outlined.WifiOff, contentDescription = null, tint = Farbe.text, modifier = Modifier.size(28.dp))
            Titel(t.fehlerTitel, Modifier.testTag("verbindungsprobleme"))
        }
        Fliesstext(t.fehlerText)
        Karte {
            t.hilfe.forEachIndexed { i, punkt ->
                Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp)) {
                    Text("${i + 1}.", style = Schrift.text, color = Farbe.leise)
                    Fliesstext(punkt)
                }
            }
        }
        val s = app.tor
        if (s != null && (s.phase == TorPhase.STARTET || s.phase == TorPhase.BLOCKIERT)) {
            TorFortschritt(s)
        } else if (s?.phase == TorPhase.BEREIT) {
            Fliesstext("Verbunden über Tor.", farbe = Farbe.gut)
        }
        Knopf(
            t.erneutVersuchen,
            Modifier.testTag("tor-erneut"),
            aktiv = s?.phase != TorPhase.BEREIT,
            laeuft = app.torVersuchLaeuft,
        ) { bereich.launch { app.torErneutVersuchen() } }
        Text(
            (if (detailsOffen) "▾ " else "▸ ") + t.detailsTitel,
            style = Schrift.knopf,
            color = Farbe.text,
            modifier = Modifier.fillMaxWidth().clickable(role = Role.Button) { detailsOffen = !detailsOffen }
                .padding(vertical = 12.dp).testTag("tor-details"),
        )
        if (detailsOffen) {
            Column(verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.XS.dp)) {
                TorAnzeige.details(app.tor).forEach {
                    Text(it, style = Schrift.info.copy(fontFamily = FontFamily.Monospace), color = Farbe.leise)
                }
            }
        }
        if (schliessen != null) Knopf("Schließen", art = Knopfart.ZWEIT, onClick = schliessen)
    }
}

/** The core could not be opened. */
@Composable
fun Defekt(text: String) {
    Blatt {
        Titel("mmd. chat lässt sich nicht öffnen")
        Fliesstext(text, leise = true)
    }
}

/** Section label used on several onboarding steps. */
@Composable
fun AbschnittText(text: String) = Abschnitt(text)
