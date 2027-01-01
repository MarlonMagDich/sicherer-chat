package de.marlonmagdich.chat.ansichten

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.gestaltung.Fliesstext
import de.marlonmagdich.chat.gestaltung.Karte
import de.marlonmagdich.chat.gestaltung.Schrift
import de.marlonmagdich.chat.gestaltung.Tokens
import de.marlonmagdich.chat.gestaltung.formFeld

/** Card title (`.font(.kartentitel)`). */
@Composable
fun Kartentitel(text: String, modifier: Modifier = Modifier) {
    Text(text, style = Schrift.kartentitel, color = Farbe.text, modifier = modifier)
}

/** Card with title and explanation used across the settings screens. */
@Composable
fun Einstellungskarte(titel: String, text: String, modifier: Modifier = Modifier, inhalt: @Composable ColumnScope.() -> Unit = {}) {
    Karte(modifier) {
        Kartentitel(titel)
        Fliesstext(text, leise = true, klein = true)
        inhalt()
    }
}

/** `.warnkasten()` with arbitrary content (danger border). */
@Composable
fun WarnKarte(modifier: Modifier = Modifier, inhalt: @Composable ColumnScope.() -> Unit) {
    Column(
        modifier.fillMaxWidth().border(1.dp, Farbe.gefahr, formFeld).padding(horizontal = 14.4.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp),
        content = inhalt,
    )
}

/** Small inline text button (iOS plain `Button` in a row). */
@Composable
fun TextKnopf(text: String, modifier: Modifier = Modifier, farbe: Color? = null, aktiv: Boolean = true, onClick: () -> Unit) {
    TextButton(onClick, modifier, enabled = aktiv) {
        Text(text, style = Schrift.info, color = if (aktiv) farbe ?: Farbe.akzent else Farbe.leise)
    }
}

/** Header of a full-screen sheet (no navigation back arrow): title plus one action. */
@Composable
fun BogenKopf(titel: String, aktion: String, tag: String? = null, onAktion: () -> Unit) {
    Column(Modifier.fillMaxWidth()) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(start = Tokens.Abstand.M.dp, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp),
        ) {
            Text(titel, style = Schrift.kartentitel, color = Farbe.text, modifier = Modifier.weight(1f).testTag("kopf-titel"))
            TextButton(onAktion, if (tag != null) Modifier.testTag(tag) else Modifier) {
                Text(aktion, style = Schrift.knopf, color = Farbe.akzent)
            }
        }
        HorizontalDivider(color = Farbe.rand)
    }
}

/**
 * Confirmation (iOS confirmationDialog/alert), styled like the lock screen dialog. Without
 * [bestaetigen] only „Abbrechen“ is offered.
 */
@Composable
fun Rueckfrage(
    titel: String,
    text: String? = null,
    bestaetigen: String?,
    gefahr: Boolean = true,
    abbrechen: String = "Abbrechen",
    onSchliessen: () -> Unit,
    onBestaetigen: () -> Unit = {},
) {
    AlertDialog(
        onDismissRequest = onSchliessen,
        title = { Text(titel) },
        text = text?.let { { Text(it) } },
        confirmButton = {
            if (bestaetigen != null) {
                TextButton({ onSchliessen(); onBestaetigen() }, Modifier.testTag("bestaetigen")) {
                    Text(bestaetigen, color = if (gefahr) Farbe.gefahr else Farbe.text)
                }
            }
        },
        dismissButton = { TextButton(onSchliessen) { Text(abbrechen, color = Farbe.text) } },
        containerColor = Farbe.flaeche,
        titleContentColor = Farbe.text,
        textContentColor = Farbe.text,
    )
}

/** Menu picker (iOS `Picker` in menu style): label left, current value right, below it if both do not fit. */
@Composable
fun <T> Menueauswahl(
    titel: String,
    optionen: List<Pair<T, String>>,
    gewaehlt: T,
    modifier: Modifier = Modifier,
    tag: String? = null,
    aktiv: Boolean = true,
    onWahl: (T) -> Unit,
) {
    var offen by remember { mutableStateOf(false) }
    FlowRow(
        modifier.fillMaxWidth().heightIn(min = Tokens.TIPPFLAECHE.dp)
            .clickable(enabled = aktiv, role = Role.DropdownList) { offen = true }
            .then(if (tag != null) Modifier.testTag(tag) else Modifier),
        itemVerticalAlignment = Alignment.CenterVertically,
        verticalArrangement = Arrangement.Center,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(titel, style = Schrift.text, color = Farbe.text, modifier = Modifier.padding(end = Tokens.Abstand.S.dp))
        Box {
            Text(
                (optionen.firstOrNull { it.first == gewaehlt }?.second ?: "") + " ▾",
                style = Schrift.text, color = if (aktiv) Farbe.akzent else Farbe.leise,
            )
            DropdownMenu(offen, { offen = false }, containerColor = Farbe.flaeche) {
                optionen.forEach { (wert, text) ->
                    DropdownMenuItem(
                        modifier = if (tag != null) Modifier.testTag("$tag-option") else Modifier,
                        text = { Text(text, style = Schrift.text, color = Farbe.text) },
                        onClick = {
                            offen = false
                            if (wert != gewaehlt) onWahl(wert)
                        },
                        trailingIcon = if (wert == gewaehlt) {
                            { Icon(Icons.Outlined.Check, contentDescription = "Ausgewählt", tint = Farbe.text) }
                        } else {
                            null
                        },
                    )
                }
            }
        }
    }
}

/** Switch row (iOS `Toggle`) with the whole line as touch target. */
@Composable
fun Schalter(text: String, an: Boolean, tag: String? = null, onAendern: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = Tokens.TIPPFLAECHE.dp)
            .toggleable(value = an, role = Role.Switch, onValueChange = onAendern)
            .then(if (tag != null) Modifier.testTag(tag) else Modifier),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp),
    ) {
        Text(text, style = Schrift.text, color = Farbe.text, modifier = Modifier.weight(1f))
        Switch(
            checked = an, onCheckedChange = null,
            colors = SwitchDefaults.colors(
                checkedTrackColor = Farbe.akzent, checkedThumbColor = Farbe.knopfText,
                uncheckedTrackColor = Farbe.flaeche, uncheckedThumbColor = Farbe.leise, uncheckedBorderColor = Farbe.feldRand,
            ),
        )
    }
}

/** System share sheet for a link or text (iOS `ShareLink`). */
fun teilen(c: Context, text: String) {
    val senden = Intent(Intent.ACTION_SEND).apply {
        type = "text/plain"
        putExtra(Intent.EXTRA_TEXT, text)
    }
    try {
        c.startActivity(Intent.createChooser(senden, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    } catch (_: android.content.ActivityNotFoundException) {
    }
}

/** Plain clipboard for non-secret codes (secrets go through `Zwischenablage`). */
fun kopieren(c: Context, text: String) {
    c.getSystemService(ClipboardManager::class.java)?.setPrimaryClip(ClipData.newPlainText("mmd. chat", text))
}

/** The activity behind a Compose context. */
tailrec fun Context.aktivitaet(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.aktivitaet()
    else -> null
}
