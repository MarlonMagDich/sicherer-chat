package de.marlonmagdich.chat.gestaltung

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp

/** Colours of tokens.css for the current scheme (dark default, light via system setting). */
@Immutable
data class Farben(
    val hintergrund: Color,
    val flaeche: Color,
    val text: Color,
    val leise: Color,
    val grau: Color,
    val rand: Color,
    val randHover: Color,
    val akzent: Color,
    val knopf: Color,
    val knopfText: Color,
    val feldRand: Color,
    val kopf: Color,
    val gut: Color,
    val gefahr: Color,
) {
    companion object {
        fun von(dunkel: Boolean): Farben {
            fun f(name: String): Color {
                val p = Tokens.farbe(name)
                val w = if (dunkel) p.dunkel else p.hell
                return Color((0xFF000000 or w.rgb).toInt()).copy(alpha = w.deckkraft)
            }
            return Farben(
                f("bg"), f("fl"), f("text"), f("leise"), f("grau"), f("rand"), f("rand-hover"),
                f("akzent"), f("knopf"), f("knopf-text"), f("feld-rand"), f("kopf-bg"), f("gut"), f("gefahr"),
            )
        }
    }
}

val LokaleFarben = staticCompositionLocalOf { Farben.von(true) }

/** Type scale (system sans; the web used Inter → system fallbacks). */
object Schrift {
    val titel = TextStyle(fontSize = 28.sp, fontWeight = FontWeight.ExtraBold, letterSpacing = Tokens.LAUFWEITE_H1.em, lineHeight = 34.sp)
    val abschnitt = TextStyle(fontSize = 12.sp, fontWeight = FontWeight.SemiBold, letterSpacing = Tokens.LAUFWEITE_H2.em)
    val kartentitel = TextStyle(fontSize = 17.sp, fontWeight = FontWeight.Bold)
    val text = TextStyle(fontSize = 16.sp, lineHeight = 23.sp)
    val info = TextStyle(fontSize = 14.sp, lineHeight = 20.sp)
    val marke = TextStyle(fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
    val knopf = TextStyle(fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
}

/** App theme: tokens as CompositionLocal plus a matching Material 3 scheme for system widgets. */
@Composable
fun SichererChatThema(dunkel: Boolean = isSystemInDarkTheme(), inhalt: @Composable () -> Unit) {
    val f = Farben.von(dunkel)
    val schema = if (dunkel) {
        darkColorScheme(
            primary = f.akzent, onPrimary = f.knopfText, background = f.hintergrund, onBackground = f.text,
            surface = f.flaeche, onSurface = f.text, onSurfaceVariant = f.leise, outline = f.feldRand,
            outlineVariant = f.rand, error = f.gefahr, surfaceContainer = f.flaeche, surfaceContainerHigh = f.flaeche,
            surfaceContainerHighest = f.flaeche, surfaceContainerLow = f.flaeche,
        )
    } else {
        lightColorScheme(
            primary = f.akzent, onPrimary = f.knopfText, background = f.hintergrund, onBackground = f.text,
            surface = f.flaeche, onSurface = f.text, onSurfaceVariant = f.leise, outline = f.feldRand,
            outlineVariant = f.rand, error = f.gefahr, surfaceContainer = f.flaeche, surfaceContainerHigh = f.flaeche,
            surfaceContainerHighest = f.flaeche, surfaceContainerLow = f.flaeche,
        )
    }
    CompositionLocalProvider(LokaleFarben provides f) {
        MaterialTheme(colorScheme = schema, typography = Typography(bodyLarge = Schrift.text, bodyMedium = Schrift.info), content = inhalt)
    }
}

/** Shortcut: `Farbe.leise` inside composables. */
val Farbe: Farben
    @Composable get() = LokaleFarben.current
