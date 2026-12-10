package de.marlonmagdich.chat.ansichten

import androidx.compose.animation.Crossfade
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.Koppeln
import de.marlonmagdich.chat.logik.Registrierung

/** Switches between the screen families of [AppModell.Phase]. */
@Composable
fun Wurzel(app: AppModell) {
    val phase = app.phase
    Box(Modifier.fillMaxSize().background(Farbe.hintergrund).safeDrawingPadding()) {
        Column(Modifier.fillMaxSize()) {
            val tor = app.tor
            if (app.torLaedt && tor != null && phase != AppModell.Phase.Start && phase != AppModell.Phase.Gesperrt) {
                TorLeiste(tor)
            }
            Box(Modifier.weight(1f)) {
                Crossfade(phase::class, label = "phase") { _ -> Phasenansicht(app, app.phase) }
            }
        }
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
        AppModell.Phase.Registrieren -> if (k != null) RegistrierenAnsicht(app, remember(k) { Registrierung(k, bereich) })
        AppModell.Phase.Koppeln -> if (k != null) KoppelnAnsicht(app, remember(k) { Koppeln(k, bereich) })
        AppModell.Phase.Gesperrt -> if (k != null) EntsperrenAnsicht(app, k)
        AppModell.Phase.Einfuehrung -> Einfuehrung(app)
        AppModell.Phase.Offen -> Hauptansicht(app)
        is AppModell.Phase.Defekt -> Defekt(phase.text)
    }
}
