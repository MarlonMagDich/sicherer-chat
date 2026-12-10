package de.marlonmagdich.chat.gestaltung

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay

private val formKarte = RoundedCornerShape(Tokens.RADIUS_KARTE.dp)
val formFeld = RoundedCornerShape(Tokens.RADIUS.dp)

/** Page heading (h1). */
@Composable
fun Titel(text: String, modifier: Modifier = Modifier) {
    Text(text, style = Schrift.titel, color = Farbe.text, modifier = modifier.semantics { heading() })
}

/** Section heading (h2): uppercase, muted. */
@Composable
fun Abschnitt(text: String, modifier: Modifier = Modifier) {
    Text(text.uppercase(), style = Schrift.abschnitt, color = Farbe.leise, modifier = modifier.semantics { heading() })
}

/** Body text, optionally muted. */
@Composable
fun Fliesstext(text: String, modifier: Modifier = Modifier, leise: Boolean = false, klein: Boolean = false, farbe: Color? = null) {
    Text(
        text,
        style = if (klein) Schrift.info else Schrift.text,
        color = farbe ?: if (leise) Farbe.leise else Farbe.text,
        modifier = modifier,
    )
}

/** `.karte`: surface, border, large radius. */
@Composable
fun Karte(modifier: Modifier = Modifier, inhalt: @Composable ColumnScope.() -> Unit) {
    Column(
        modifier
            .fillMaxWidth()
            .background(Farbe.flaeche, formKarte)
            .border(1.dp, Farbe.rand, formKarte)
            .padding(horizontal = Tokens.KARTE_POLSTER_WAAGRECHT.dp, vertical = Tokens.KARTE_POLSTER_SENKRECHT.dp),
        verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp),
        content = inhalt,
    )
}

/** `.warnung`: danger border around a note. */
@Composable
fun Warnkasten(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        style = Schrift.text,
        color = Farbe.text,
        modifier = modifier
            .fillMaxWidth()
            .border(1.dp, Farbe.gefahr, formFeld)
            .padding(horizontal = 14.4.dp, vertical = 12.dp),
    )
}

/** Scrolling page with the standard padding and readable width. */
@Composable
fun Blatt(modifier: Modifier = Modifier, inhalt: @Composable ColumnScope.() -> Unit) {
    Seite(modifier) {
        Column(
            Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .imePadding()
                .padding(horizontal = Tokens.Abstand.M.dp, vertical = Tokens.Abstand.L.dp),
            verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.M.dp),
            content = inhalt,
        )
    }
}

/** Screen background, centred readable width. */
@Composable
fun Seite(modifier: Modifier = Modifier, inhalt: @Composable BoxScope.() -> Unit) {
    Box(Modifier.fillMaxSize().background(Farbe.hintergrund), contentAlignment = Alignment.TopCenter) {
        Box(modifier.widthIn(max = Tokens.BREITE.dp).fillMaxSize(), content = inhalt)
    }
}

enum class Knopfart { HAUPT, ZWEIT, GEFAHR }

/** `.knopf` / `.knopf.zweit` / `.knopf.gefahr`, min. 48 dp touch target. */
@Composable
fun Knopf(
    text: String,
    modifier: Modifier = Modifier,
    art: Knopfart = Knopfart.HAUPT,
    aktiv: Boolean = true,
    laeuft: Boolean = false,
    breit: Boolean = true,
    onClick: () -> Unit,
) {
    val f = Farbe
    val m = modifier
        .then(if (breit) Modifier.fillMaxWidth() else Modifier)
        .heightIn(min = Tokens.TIPPFLAECHE.dp)
    val polster = androidx.compose.foundation.layout.PaddingValues(
        horizontal = Tokens.KNOPF_POLSTER_WAAGRECHT.dp, vertical = Tokens.KNOPF_POLSTER_SENKRECHT.dp,
    )
    val inhalt: @Composable () -> Unit = {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp)) {
            if (laeuft) {
                CircularProgressIndicator(
                    Modifier.size(16.dp),
                    strokeWidth = 2.dp,
                    color = if (art == Knopfart.ZWEIT) f.text else f.knopfText,
                )
            }
            Text(text, style = Schrift.knopf, textAlign = androidx.compose.ui.text.style.TextAlign.Center)
        }
    }
    when (art) {
        Knopfart.ZWEIT -> OutlinedButton(
            onClick = onClick,
            enabled = aktiv && !laeuft,
            modifier = m,
            shape = formFeld,
            contentPadding = polster,
            border = BorderStroke(1.dp, if (aktiv) f.feldRand else f.randHover),
            colors = ButtonDefaults.outlinedButtonColors(contentColor = f.text, disabledContentColor = f.leise),
        ) { inhalt() }
        else -> {
            val hg = if (art == Knopfart.GEFAHR) f.gefahr else f.knopf
            Button(
                onClick = onClick,
                enabled = aktiv && !laeuft,
                modifier = m.alpha(if (aktiv && !laeuft) 1f else Tokens.DECKKRAFT_INAKTIV),
                shape = formFeld,
                contentPadding = polster,
                colors = ButtonDefaults.buttonColors(
                    containerColor = hg, contentColor = f.knopfText,
                    disabledContainerColor = hg, disabledContentColor = f.knopfText,
                ),
            ) { inhalt() }
        }
    }
}

/** `.feld`: label, input, info line. `geheim` = passphrase input (no suggestions, masked optional). */
@Composable
fun Feld(
    titel: String,
    wert: String,
    onWert: (String) -> Unit,
    modifier: Modifier = Modifier,
    info: String? = null,
    infoFarbe: Color? = null,
    ungueltig: Boolean = false,
    platzhalter: String? = null,
    geheim: Boolean = false,
    verdeckt: Boolean = false,
    einzeilig: Boolean = true,
    tastatur: KeyboardType = KeyboardType.Text,
    tag: String? = null,
) {
    val f = Farbe
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.8.dp)) {
        Text(titel, style = Schrift.knopf, color = f.text)
        OutlinedTextField(
            value = wert,
            onValueChange = onWert,
            modifier = Modifier.fillMaxWidth().heightIn(min = Tokens.TIPPFLAECHE.dp).then(if (tag != null) Modifier.testTag(tag) else Modifier),
            singleLine = einzeilig,
            isError = ungueltig,
            placeholder = platzhalter?.let { { Text(it, color = f.leise) } },
            shape = formFeld,
            textStyle = Schrift.text.copy(color = f.text),
            visualTransformation = if (verdeckt) PasswordVisualTransformation() else VisualTransformation.None,
            // Passphrases (BA-23/T02 port): no autocorrect, suggestions or capitalisation; Android
            // keyboards honour `autoCorrectEnabled = false` + password types as „incognito“.
            keyboardOptions = if (geheim) {
                KeyboardOptions(
                    capitalization = KeyboardCapitalization.None,
                    autoCorrectEnabled = false,
                    keyboardType = if (verdeckt) KeyboardType.Password else KeyboardType.Password,
                )
            } else {
                KeyboardOptions(keyboardType = tastatur)
            },
            colors = OutlinedTextFieldDefaults.colors(
                focusedBorderColor = f.akzent, unfocusedBorderColor = f.feldRand, errorBorderColor = f.gefahr,
                focusedContainerColor = f.flaeche, unfocusedContainerColor = f.flaeche, errorContainerColor = f.flaeche,
                cursorColor = f.akzent,
            ),
        )
        if (info != null) Text(info, style = Schrift.info, color = infoFarbe ?: f.leise)
    }
}

enum class Markenton { NEUTRAL, GUT, GEFAHR }

/** `.marke`: contact state / device type badge. */
@Composable
fun Marke(text: String, ton: Markenton = Markenton.NEUTRAL, modifier: Modifier = Modifier) {
    val f = Farbe
    val farbe = when (ton) {
        Markenton.NEUTRAL -> f.leise
        Markenton.GUT -> f.gut
        Markenton.GEFAHR -> f.gefahr
    }
    Text(
        text,
        style = Schrift.marke,
        color = farbe,
        maxLines = 1,
        modifier = modifier
            .border(1.dp, if (ton == Markenton.NEUTRAL) f.feldRand else farbe, RoundedCornerShape(50))
            .padding(horizontal = 8.8.dp, vertical = 1.6.dp),
    )
}

/** Error line (`.fehlertext`, live region). */
@Composable
fun Fehlerzeile(text: String?) {
    if (!text.isNullOrEmpty()) {
        Text(
            text,
            style = Schrift.info,
            color = Farbe.gefahr,
            modifier = Modifier.testTag("fehler").semantics { liveRegion = LiveRegionMode.Polite },
        )
    }
}

/** Success line. */
@Composable
fun Meldungszeile(text: String?) {
    if (!text.isNullOrEmpty()) {
        Text(text, style = Schrift.info, color = Farbe.gut, modifier = Modifier.testTag("meldung").semantics { liveRegion = LiveRegionMode.Polite })
    }
}

/**
 * Loading indicator (D-34, AE-18): spinner with text in a small floating capsule. Appears only
 * after 0.3 s so quick local reloads do not flicker, and never shifts the content.
 */
@Composable
fun LadeAnzeige(laedt: Boolean, modifier: Modifier = Modifier, text: String = "Wird geladen …") {
    var sichtbar by remember { mutableStateOf(false) }
    LaunchedEffect(laedt) {
        if (laedt) {
            delay(300)
            sichtbar = true
        } else {
            sichtbar = false
        }
    }
    if (laedt && sichtbar) {
        val f = Farbe
        Row(
            modifier
                .padding(top = Tokens.Abstand.S.dp)
                .background(f.flaeche, RoundedCornerShape(50))
                .border(1.dp, f.rand, RoundedCornerShape(50))
                .padding(horizontal = 14.dp, vertical = 8.dp)
                .testTag("laden"),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp),
        ) {
            CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp, color = f.text)
            Text(text, style = Schrift.info, color = f.leise)
        }
    }
}

/** Box that overlays the loading capsule at the top centre of its content. */
@Composable
fun MitLadeAnzeige(laedt: Boolean, modifier: Modifier = Modifier, text: String = "Wird geladen …", inhalt: @Composable BoxScope.() -> Unit) {
    Box(modifier) {
        inhalt()
        LadeAnzeige(laedt, Modifier.align(Alignment.TopCenter), text)
    }
}

/** Segmented choice (iOS `.segmented` picker): one of a few options. */
@Composable
fun <T> Auswahl(optionen: List<Pair<T, String>>, gewaehlt: T, modifier: Modifier = Modifier, onWahl: (T) -> Unit) {
    val f = Farbe
    SingleChoiceSegmentedButtonRow(modifier.fillMaxWidth()) {
        optionen.forEachIndexed { i, (wert, text) ->
            SegmentedButton(
                selected = wert == gewaehlt,
                onClick = { onWahl(wert) },
                shape = SegmentedButtonDefaults.itemShape(i, optionen.size),
                icon = {},
                colors = SegmentedButtonDefaults.colors(
                    activeContainerColor = f.knopf, activeContentColor = f.knopfText, activeBorderColor = f.feldRand,
                    inactiveContainerColor = f.flaeche, inactiveContentColor = f.text, inactiveBorderColor = f.feldRand,
                ),
            ) { Text(text, style = Schrift.info, maxLines = 1) }
        }
    }
}
