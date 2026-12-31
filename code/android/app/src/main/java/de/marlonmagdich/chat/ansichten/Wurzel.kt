package de.marlonmagdich.chat.ansichten

import androidx.compose.animation.Crossfade
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import de.marlonmagdich.chat.dienste.Geraeteeinstellungen
import de.marlonmagdich.chat.dienste.Geraetewarnung
import de.marlonmagdich.chat.gestaltung.Blatt
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.gestaltung.Fliesstext
import de.marlonmagdich.chat.gestaltung.Knopf
import de.marlonmagdich.chat.gestaltung.Knopfart
import de.marlonmagdich.chat.gestaltung.Titel
import de.marlonmagdich.chat.gestaltung.Warnkasten
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.Koppeln
import de.marlonmagdich.chat.logik.Registrierung
import kotlinx.coroutines.delay

/** Switches between the screen families of [AppModell.Phase]. */
@Composable
fun Wurzel(app: AppModell) {
    val phase = app.phase
    Box(Modifier.fillMaxSize().background(Farbe.hintergrund).safeDrawingPadding()) {
        Column(Modifier.fillMaxSize()) {
            val tor = app.tor
            if (app.torLaedt && tor != null && phase != AppModell.Phase.Start && !app.wartetAufTor) {
                TorLeiste(tor)
            }
            Box(Modifier.weight(1f)) {
                Crossfade(phase::class, label = "phase") { _ -> Phasenansicht(app, app.phase) }
            }
        }
    }
    if (Geraeteeinstellungen.warnungZeigen && phase != AppModell.Phase.Start) {
        Rueckfrage(
            titel = Geraetewarnung.TITEL,
            text = "${Geraetewarnung.BEFUND}\n\n${Geraetewarnung.GRUNDSATZ}",
            bestaetigen = null,
            abbrechen = "Verstanden",
            onSchliessen = { Geraeteeinstellungen.warnungBestaetigt = true },
        )
    }
    // Before there is an account, a waiting code can expire while these screens are up (FE-15).
    if ((phase == AppModell.Phase.Willkommen || phase == AppModell.Phase.Registrieren) &&
        (app.links.konto != null || app.links.kontakt != null)
    ) {
        LaunchedEffect(Unit) {
            while (true) {
                app.links.pruefen()
                delay(10_000)
            }
        }
    }
    app.links.hinweis?.let {
        Rueckfrage(titel = "Einladungslink", text = it, bestaetigen = null, abbrechen = "Verstanden", onSchliessen = { app.links.hinweis = null })
    }
    if (app.torProblemZeigen && phase != AppModell.Phase.Start) {
        Dialog(
            onDismissRequest = { app.torProblemSchliessen() },
            properties = DialogProperties(usePlatformDefaultWidth = false),
        ) {
            Box(Modifier.fillMaxSize().background(Farbe.hintergrund).safeDrawingPadding()) {
                VerbindungsproblemeAnsicht(app) { app.torProblemSchliessen() }
            }
        }
    }
}

@Composable
private fun Phasenansicht(app: AppModell, phase: AppModell.Phase) {
    val bereich = rememberCoroutineScope()
    val k = app.klient
    when (phase) {
        AppModell.Phase.Start -> TorStartAnsicht(app)
        AppModell.Phase.Willkommen -> Willkommen(app)
        AppModell.Phase.Registrieren -> if (k != null) {
            val konto = app.links.konto?.code
            val modell = remember(k) {
                Registrierung(k, bereich, konto.orEmpty()) {
                    app.links.pruefen()
                    app.links.konto?.code
                }
            }
            LaunchedEffect(konto) { modell.linkUebernehmen(konto) }
            RegistrierenAnsicht(app, modell)
        }
        AppModell.Phase.Koppeln -> if (k != null) KoppelnAnsicht(app, remember(k) { Koppeln(k, bereich) })
        AppModell.Phase.Gesperrt -> if (Geraeteeinstellungen.entsperrenGesperrt) UnsicherGesperrt(app) else if (k != null) key(app.sperrStand) { EntsperrenAnsicht(app, k) }
        AppModell.Phase.Einfuehrung -> Einfuehrung(app)
        AppModell.Phase.Offen -> Hauptansicht(app)
        is AppModell.Phase.Defekt -> Defekt(phase.text)
    }
}

/**
 * Unlock refused on a device with signs of root (setting „Auf unsicheren Geräten nicht
 * entsperren“, BA-25 T04). Only the local data can be deleted here.
 */
@Composable
internal fun UnsicherGesperrt(app: AppModell) {
    var fragen by remember { mutableStateOf(false) }
    Blatt(Modifier.testTag("unsicher-gesperrt")) {
        Titel(Geraetewarnung.TITEL)
        Warnkasten(Geraetewarnung.GRUNDSATZ)
        Fliesstext(Geraetewarnung.GESPERRT, leise = true)
        Knopf("Daten auf diesem Gerät löschen", art = Knopfart.GEFAHR) { fragen = true }
    }
    if (fragen) {
        Rueckfrage(
            titel = "Alle Daten auf diesem Gerät löschen?",
            text = "Chats und Schlüssel auf diesem Gerät werden gelöscht. Dein Konto bleibt auf deinen anderen Geräten erhalten.",
            bestaetigen = "Löschen",
            onSchliessen = { fragen = false },
            onBestaetigen = { app.lokalLoeschen() },
        )
    }
}
