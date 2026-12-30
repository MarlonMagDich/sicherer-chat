package de.marlonmagdich.chat.gestaltung

import android.database.ContentObserver
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.dp
import de.marlonmagdich.chat.logik.Geruestart
import de.marlonmagdich.chat.logik.Pulsieren

/** „Animationen entfernen“ (accessibility) or animator duration 0: no pulsing. Follows changes while shown. */
@Composable
fun bewegungReduziert(): Boolean {
    val r = LocalContext.current.contentResolver
    fun lesen() = Settings.Global.getFloat(r, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f
    var reduziert by remember(r) { mutableStateOf(lesen()) }
    DisposableEffect(r) {
        val beobachter = object : ContentObserver(Handler(Looper.getMainLooper())) {
            override fun onChange(selbst: Boolean) {
                reduziert = lesen()
            }
        }
        r.registerContentObserver(Settings.Global.getUriFor(Settings.Global.ANIMATOR_DURATION_SCALE), false, beobachter)
        reduziert = lesen()
        onDispose { r.unregisterContentObserver(beobachter) }
    }
    return reduziert
}

/** Pulsing opacity (AE-23); a fixed one with reduced motion. */
@Composable
fun Modifier.pulsieren(an: Boolean = true): Modifier {
    if (!an) return this
    val ruhig = bewegungReduziert()
    val ziel = Pulsieren.ziel(an, ruhig)
    if (ruhig) return this.alpha(ziel)
    val deckkraft by rememberInfiniteTransition(label = "puls").animateFloat(
        Pulsieren.HELL, ziel, infiniteRepeatable(tween(Pulsieren.DAUER_MS), RepeatMode.Reverse), label = "deckkraft",
    )
    return this.graphicsLayer { alpha = deckkraft }
}

/** Skeleton tiles in place of content that is still loading (AE-23). */
@Composable
fun Geruest(art: Geruestart, modifier: Modifier = Modifier, anzahl: Int = Int.MAX_VALUE) {
    Column(
        modifier.fillMaxWidth().pulsieren().testTag("geruest")
            .clearAndSetSemantics { contentDescription = Geruestart.TEXT },
        verticalArrangement = Arrangement.spacedBy(if (art == Geruestart.ZEILEN) 0.dp else Tokens.Abstand.M.dp),
    ) {
        art.kacheln.take(anzahl).forEachIndexed { i, zeilen ->
            when (art) {
                Geruestart.ZEILEN -> GeruestZeilen(zeilen, Modifier.padding(vertical = 12.dp))
                Geruestart.KARTEN -> Karte { GeruestZeilen(zeilen) }
                Geruestart.BLASEN -> Box(Modifier.fillMaxWidth(), contentAlignment = if (i % 2 == 0) Alignment.CenterStart else Alignment.CenterEnd) {
                    Box(Modifier.fillMaxWidth(zeilen.first()).height(40.dp).background(Farbe.rand, RoundedCornerShape(Tokens.RADIUS_KARTE.dp)))
                }
            }
        }
    }
}

/** Bar in place of one text line in [stil]: as high as that line, so nothing moves when the text comes. */
@Composable
fun Geruestzeile(breite: Float, stil: TextStyle, modifier: Modifier = Modifier) {
    Box(modifier.fillMaxWidth(), contentAlignment = Alignment.CenterStart) {
        Text("", style = stil, maxLines = 1)
        Box(Modifier.fillMaxWidth(breite).height(12.dp).background(Farbe.rand, RoundedCornerShape(4.dp)))
    }
}

/** Skeleton of the chat list: rows with the geometry of the real ones (`ChatZeile`, BA-37). */
@Composable
fun GeruestChats() {
    Column(
        Modifier.fillMaxWidth().testTag("geruest").clearAndSetSemantics { contentDescription = Geruestart.TEXT },
    ) {
        Geruestart.ZEILEN.kacheln.forEach { (titel, vorschau) ->
            Column(
                Modifier.fillMaxWidth().pulsieren().padding(horizontal = Tokens.Abstand.M.dp, vertical = 12.dp),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Geruestzeile(titel, Schrift.text)
                Geruestzeile(vorschau, Schrift.info)
            }
            HorizontalDivider(color = Farbe.rand)
        }
    }
}

/** Bars in place of text lines, the first one (title) a little higher. */
@Composable
private fun GeruestZeilen(breiten: List<Float>, modifier: Modifier = Modifier) {
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp)) {
        breiten.forEachIndexed { i, b ->
            Box(Modifier.fillMaxWidth(b).height(if (i == 0) 16.dp else 12.dp).background(Farbe.rand, RoundedCornerShape(4.dp)))
        }
    }
}
