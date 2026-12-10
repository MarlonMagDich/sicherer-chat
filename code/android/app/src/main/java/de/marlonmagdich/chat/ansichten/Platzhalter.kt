package de.marlonmagdich.chat.ansichten

import androidx.compose.runtime.Composable
import de.marlonmagdich.chat.gestaltung.Blatt
import de.marlonmagdich.chat.gestaltung.Titel
import de.marlonmagdich.chat.logik.AppModell

@Composable
fun Hauptansicht(app: AppModell) {
    Blatt { Titel("Chats") }
}
