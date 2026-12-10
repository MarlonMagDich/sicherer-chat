package de.marlonmagdich.chat.ansichten

import androidx.compose.runtime.Composable
import de.marlonmagdich.chat.gestaltung.Blatt
import de.marlonmagdich.chat.gestaltung.Fliesstext
import de.marlonmagdich.chat.gestaltung.Titel
import de.marlonmagdich.chat.logik.AppModell

/** Switches between the screen families of [AppModell.Phase]. */
@Composable
fun Wurzel(app: AppModell) {
    Blatt {
        Titel("Sicherer Chat")
        Fliesstext("Ende-zu-Ende- und quantensicher verschlüsselter Chat mit deinen Kontakten.", leise = true)
    }
}
