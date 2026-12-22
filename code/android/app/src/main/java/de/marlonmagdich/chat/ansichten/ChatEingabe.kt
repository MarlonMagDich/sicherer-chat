package de.marlonmagdich.chat.ansichten

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Mic
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import androidx.compose.material.icons.filled.ArrowCircleUp
import androidx.compose.material.icons.filled.LooksOne
import androidx.compose.material.icons.outlined.AttachFile
import androidx.compose.material.icons.outlined.LooksOne
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.gestaltung.Fehlerzeile
import de.marlonmagdich.chat.gestaltung.Fliesstext
import de.marlonmagdich.chat.gestaltung.Schrift
import de.marlonmagdich.chat.gestaltung.Tokens
import de.marlonmagdich.chat.gestaltung.formFeld
import de.marlonmagdich.chat.logik.ChatModell
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

@Composable
fun ChatEingabe(modell: ChatModell, onBild: () -> Unit, onDatei: () -> Unit, onKamera: (() -> Unit)? = null) {
    val bereich = rememberCoroutineScope()
    var menue by remember { mutableStateOf(false) }
    // Voice message (R-36): microphone permission on first use, recording discarded on leave.
    val c = LocalContext.current
    val aufnahme = remember { Sprachaufnahme(c.applicationContext) }
    val mikrofon = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ja ->
        if (ja) aufnahme.starten() else aufnahme.fehler = "Ohne Mikrofonzugriff kann keine Sprachnachricht aufgenommen werden. Du kannst ihn in den Systemeinstellungen erlauben."
    }
    DisposableEffect(Unit) { onDispose { if (aufnahme.laeuft) aufnahme.abbrechen() } }
    // Typing signal (AE-23), also when sending clears the field.
    LaunchedEffect(modell) { snapshotFlow { modell.entwurf }.collect { t -> launch { modell.tippenMelden(t.isNotEmpty()) } } }
    DisposableEffect(modell) { onDispose { CoroutineScope(Dispatchers.Main).launch { modell.tippenMelden(false) } } }
    Column(
        Modifier.fillMaxWidth().background(Farbe.kopf).imePadding()
            .padding(horizontal = Tokens.Abstand.M.dp, vertical = Tokens.Abstand.S.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Fehlerzeile(modell.fehler ?: aufnahme.fehler)
        if (modell.beendet) {
            Fliesstext(
                if (modell.istGruppe) {
                    "Du bist nicht mehr Mitglied dieser Gruppe. Es können keine Nachrichten mehr gesendet werden."
                } else {
                    "Dieser Chat wurde beendet. Es können keine Nachrichten mehr gesendet werden."
                },
                leise = true, klein = true,
            )
            return@Column
        }
        if (modell.einmal) EinmalSendeHinweis()
        if (aufnahme.laeuft) {
            AufnahmeLeiste(aufnahme, modell)
            return@Column
        }
        Row(verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(2.dp)) {
            Box {
                IconButton(
                    { menue = true },
                    Modifier.size(Tokens.TIPPFLAECHE.dp).testTag("anhang"),
                    enabled = !modell.pausiert && !modell.sendet,
                ) {
                    if (modell.sendet) {
                        CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp, color = Farbe.text)
                    } else {
                        Icon(Icons.Outlined.AttachFile, contentDescription = "Bild oder Datei senden", tint = if (modell.pausiert) Farbe.leise else Farbe.akzent)
                    }
                }
                DropdownMenu(menue, { menue = false }, containerColor = Farbe.flaeche) {
                    DropdownMenuItem(text = { Text("Bilder", color = Farbe.text) }, onClick = { menue = false; onBild() })
                    if (onKamera != null) {
                        DropdownMenuItem(text = { Text("Kamera", color = Farbe.text) }, onClick = { menue = false; onKamera() }, modifier = Modifier.testTag("anhang-kamera"))
                    }
                    DropdownMenuItem(text = { Text("Datei", color = Farbe.text) }, onClick = { menue = false; onDatei() })
                }
            }
            IconButton(
                { modell.einmal = !modell.einmal },
                Modifier.size(Tokens.TIPPFLAECHE.dp).testTag("einmal"),
                enabled = !modell.pausiert,
            ) {
                Icon(
                    if (modell.einmal) Icons.Filled.LooksOne else Icons.Outlined.LooksOne,
                    contentDescription = if (modell.einmal) "Einmal-Nachricht an" else "Als Einmal-Nachricht senden",
                    tint = when {
                        modell.pausiert -> Farbe.leise
                        modell.einmal -> Farbe.akzent
                        else -> Farbe.text
                    },
                )
            }
            OutlinedTextField(
                value = modell.entwurf,
                onValueChange = { modell.entwurf = it },
                modifier = Modifier.weight(1f).heightIn(min = Tokens.TIPPFLAECHE.dp).testTag("eingabe")
                    .semantics { contentDescription = "Nachricht" },
                enabled = !modell.pausiert,
                placeholder = { Text(modell.platzhalter, color = Farbe.leise, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                maxLines = 6,
                shape = formFeld,
                textStyle = Schrift.text.copy(color = Farbe.text),
                colors = OutlinedTextFieldDefaults.colors(
                    focusedBorderColor = Farbe.akzent, unfocusedBorderColor = Farbe.feldRand, disabledBorderColor = Farbe.rand,
                    focusedContainerColor = Farbe.flaeche, unfocusedContainerColor = Farbe.flaeche, disabledContainerColor = Farbe.flaeche,
                    cursorColor = Farbe.akzent,
                ),
            )
            // Empty draft: microphone for a voice message (R-36) instead of „Senden“.
            if (modell.entwurf.isBlank()) {
                IconButton(
                    {
                        if (ContextCompat.checkSelfPermission(c, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) aufnahme.starten()
                        else mikrofon.launch(Manifest.permission.RECORD_AUDIO)
                    },
                    Modifier.size(Tokens.TIPPFLAECHE.dp).testTag("aufnehmen"),
                    enabled = !modell.pausiert && !modell.sendet,
                ) {
                    Icon(
                        Icons.Filled.Mic, contentDescription = "Sprachnachricht aufnehmen",
                        tint = if (modell.pausiert || modell.sendet) Farbe.leise else Farbe.akzent, modifier = Modifier.size(28.dp),
                    )
                }
                return@Row
            }
            // Icon instead of a text button so the field keeps its width on small phones.
            IconButton(
                { bereich.launch { modell.senden() } },
                Modifier.size(Tokens.TIPPFLAECHE.dp).testTag("senden"),
                enabled = modell.sendenMoeglich,
            ) {
                Icon(
                    Icons.Filled.ArrowCircleUp, contentDescription = "Senden",
                    tint = if (modell.sendenMoeglich) Farbe.akzent else Farbe.leise, modifier = Modifier.size(32.dp),
                )
            }
        }
    }
}
