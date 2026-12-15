package de.marlonmagdich.chat.ansichten

import android.view.WindowManager
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.LooksOne
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import de.marlonmagdich.chat.gestaltung.Blatt
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.gestaltung.Fliesstext
import de.marlonmagdich.chat.gestaltung.Schrift
import de.marlonmagdich.chat.gestaltung.formFeld
import de.marlonmagdich.chat.logik.ChatModell
import de.marlonmagdich.chat.logik.Texte
import uniffi.klient.EinmalInhalt
import uniffi.klient.NachrichtAnsicht

/** Honest note shown while composing a one-time message (AE-04). */
@Composable
fun EinmalSendeHinweis() {
    Column(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}.testTag("einmal-hinweis"), verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Text("Einmal-Nachricht", style = Schrift.info.copy(fontSize = 13.sp, fontWeight = FontWeight.SemiBold), color = Farbe.text)
        Text(
            "Text, Bild oder Datei lässt sich nur ein einziges Mal öffnen und ist danach auf allen Geräten weg – auch bei dir. Bildschirmfotos oder ein Foto mit einem anderen Gerät kann Sicherer Chat nicht verhindern.",
            style = Schrift.info.copy(fontSize = 13.sp), color = Farbe.leise,
        )
    }
}

/** Bubble content of a one-time message: placeholder, tap to open. */
@Composable
fun EinmalBlase(n: NachrichtAnsicht, oeffnen: () -> Unit) {
    val text = ChatModell.einmalText(n)
    if (ChatModell.einmalOeffenbar(n)) {
        Row(
            Modifier.clickable(role = Role.Button, onClick = oeffnen).testTag("einmal-oeffnen"),
            horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Icons.Outlined.LooksOne, contentDescription = null, tint = Farbe.text, modifier = Modifier.size(20.dp))
            Text(text, style = Schrift.text, color = Farbe.text)
        }
    } else {
        val farbe = if (n.eigen) Farbe.knopfText else Farbe.leise
        Row(
            Modifier.semantics(mergeDescendants = true) {}.testTag("einmal-platzhalter"),
            horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(if (n.geoeffnet) Icons.Outlined.CheckCircle else Icons.Outlined.LooksOne, contentDescription = null, tint = farbe, modifier = Modifier.size(20.dp))
            Text(text, style = Schrift.text, color = farbe)
        }
    }
}

/**
 * Opened one-time content, full screen; closing deletes it for good. While it is shown the
 * window is FLAG_SECURE (no screenshots or screen recordings); the flag is cleared on close
 * unless it was already set before.
 */
@Composable
fun EinmalAnsicht(inhalt: EinmalInhalt, schliessen: () -> Unit) {
    val c = LocalContext.current
    DisposableEffect(Unit) {
        val fenster = c.aktivitaet()?.window
        val vorher = fenster != null && (fenster.attributes.flags and WindowManager.LayoutParams.FLAG_SECURE) != 0
        fenster?.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        onDispose { if (!vorher) fenster?.clearFlags(WindowManager.LayoutParams.FLAG_SECURE) }
    }
    BackHandler(onBack = schliessen)
    Column(Modifier.fillMaxSize().background(Farbe.hintergrund).testTag("einmal-ansicht")) {
        BogenKopf("Einmal-Nachricht", "Schließen", "einmal-schliessen", schliessen)
        Blatt {
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text("Nur jetzt sichtbar", style = Schrift.info.copy(fontSize = 13.sp, fontWeight = FontWeight.SemiBold), color = Farbe.text)
                Text(
                    "Nach dem Schließen ist diese Nachricht weg – auch auf deinen anderen Geräten. Bildschirmfotos sind während der Anzeige gesperrt. Ein Foto mit einem anderen Gerät kann Sicherer Chat aber nicht verhindern.",
                    style = Schrift.info.copy(fontSize = 13.sp), color = Farbe.leise,
                )
            }
            // One-time voice message (AE-21): closes – and is deleted – after playing.
            val sprache = inhalt.dauer
            if (sprache != null && inhalt.datei != null) {
                SprachSpieler(sprache.toInt(), daten = inhalt.datei, amEnde = schliessen)
                Text("Wird nach dem Abspielen gelöscht.", style = Schrift.info, color = Farbe.leise)
            } else inhalt.datei?.let { d ->
                val typ = inhalt.dateityp
                val bild = remember(d) { if (typ != null && Texte.istBild(typ)) Vorschaubild.dekodieren(d, 2048)?.asImageBitmap() else null }
                if (bild != null) {
                    Image(
                        bild, contentDescription = inhalt.dateiname ?: "Bild", contentScale = ContentScale.Fit,
                        modifier = Modifier.fillMaxWidth().clip(formFeld),
                    )
                } else {
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                        Icon(Icons.Outlined.Description, contentDescription = null, tint = Farbe.text, modifier = Modifier.size(20.dp))
                        Text(inhalt.dateiname ?: "Datei", style = Schrift.text, color = Farbe.text, modifier = Modifier.weight(1f, fill = false))
                        Text(Texte.groesse(d.size.toLong()), style = Schrift.text, color = Farbe.leise)
                    }
                    Fliesstext("Dateien einer Einmal-Nachricht lassen sich nicht speichern.", leise = true, klein = true)
                }
            }
            if (inhalt.text.isNotEmpty()) {
                Text(inhalt.text, style = Schrift.text.copy(fontSize = 20.sp, lineHeight = 28.sp), color = Farbe.text, modifier = Modifier.testTag("einmal-text"))
            }
        }
    }
}
