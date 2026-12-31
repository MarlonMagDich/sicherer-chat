package de.marlonmagdich.chat.ansichten

import de.marlonmagdich.chat.logik.Tipppunkte
import de.marlonmagdich.chat.gestaltung.bewegungReduziert
import androidx.compose.ui.semantics.testTag
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.runtime.key
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.animation.core.tween
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.fadeOut
import androidx.compose.animation.fadeIn
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.ui.text.style.TextAlign
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.compose.foundation.combinedClickable
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.ui.platform.testTag
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.util.Base64
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Done
import androidx.compose.material.icons.outlined.DoneAll
import androidx.compose.material.icons.outlined.ErrorOutline
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withLink
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.gestaltung.Fehlerzeile
import de.marlonmagdich.chat.gestaltung.Marke
import de.marlonmagdich.chat.gestaltung.Markenton
import de.marlonmagdich.chat.gestaltung.Schrift
import de.marlonmagdich.chat.gestaltung.Tokens
import de.marlonmagdich.chat.gestaltung.formFeld
import de.marlonmagdich.chat.gestaltung.pulsieren
import de.marlonmagdich.chat.logik.ChatModell
import de.marlonmagdich.chat.logik.Fehlertext
import de.marlonmagdich.chat.logik.Sendeanzeige
import de.marlonmagdich.chat.logik.Texte
import de.marlonmagdich.chat.logik.Zeit
import de.marlonmagdich.chat.logik.versuch
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.klient.DateiAnsicht
import uniffi.klient.NachrichtAnsicht
import uniffi.klient.restText
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import kotlin.math.max
import kotlin.math.roundToInt

/** Centered notice inside the message list (screenshot notice AE-20, group lines AE-29). */
@Composable
fun Systemzeile(text: String) {
    Text(
        text,
        style = Schrift.info.copy(fontSize = 13.sp),
        color = Farbe.leise,
        textAlign = TextAlign.Center,
        modifier = Modifier.fillMaxWidth().padding(vertical = Tokens.Abstand.XS.dp).testTag("systemzeile"),
    )
}

/**
 * Typing bubble at the end of the history (AE-27); empty while nobody types. The signal ends just
 * before the message is there, so the bubble waits a moment before it fades: [letzte] (id of the
 * last message) changes and the message takes its place at once.
 */
@Composable
fun Tippblase(namen: List<String>, gruppe: Boolean, letzte: String?) {
    var gezeigt by remember { mutableStateOf(namen) }
    if (namen.isNotEmpty() && namen != gezeigt) gezeigt = namen
    val ruhig = bewegungReduziert()
    key(letzte) {
        AnimatedVisibility(
            namen.isNotEmpty(),
            enter = if (ruhig) EnterTransition.None else fadeIn(tween(200)),
            exit = if (ruhig) ExitTransition.None else fadeOut(tween(200, 250)) + shrinkVertically(tween(200, 350)),
        ) {
            val form = RoundedCornerShape(Tokens.RADIUS_KARTE.dp)
            // One label, no live region: not read out again with every signal.
            Column(
                Modifier.padding(end = 40.dp).clearAndSetSemantics {
                    testTag = "tippblase"
                    contentDescription = Texte.tippt(gezeigt, true).orEmpty()
                },
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                if (gruppe) {
                    Text(
                        Texte.tippt(gezeigt, true).orEmpty(),
                        style = Schrift.info.copy(fontSize = 13.sp, fontWeight = FontWeight.SemiBold), color = Farbe.text,
                    )
                }
                Row(
                    Modifier.background(Farbe.flaeche, form).border(1.dp, Farbe.rand, form)
                        .padding(horizontal = 14.dp, vertical = 15.dp),
                    horizontalArrangement = Arrangement.spacedBy(5.dp),
                ) {
                    val phase = if (ruhig) null else rememberInfiniteTransition(label = "tippen").animateFloat(
                        0f, 1f, infiniteRepeatable(tween(Tipppunkte.DAUER_MS, easing = LinearEasing)), label = "phase",
                    )
                    repeat(Tipppunkte.ANZAHL) { i ->
                        Box(
                            Modifier.graphicsLayer { translationY = -5.dp.toPx() * (phase?.let { Tipppunkte.hoehe(it.value, i) } ?: 0f) }
                                .size(8.dp).background(Farbe.leise, CircleShape),
                        )
                    }
                }
            }
        }
    }
}

/** Plain text with tappable web links (no Markdown interpretation). */
object Verlinkt {
    private val muster = Regex("""https?://[^\s<>"]+""", RegexOption.IGNORE_CASE)

    fun text(s: String, stil: SpanStyle = SpanStyle(textDecoration = TextDecoration.Underline)): AnnotatedString = buildAnnotatedString {
        var i = 0
        for (m in muster.findAll(s)) {
            val url = m.value.trimEnd('.', ',', ';', ':', '!', '?', ')', ']', '\'', '"')
            if (m.range.first < i) continue
            append(s.substring(i, m.range.first))
            withLink(LinkAnnotation.Url(url, TextLinkStyles(stil))) { append(url) }
            i = m.range.first + url.length
        }
        append(s.substring(i))
    }
}

/** Small blurred-ready thumbnail as data URL (≤ 12 000 characters), same format as iOS and web. */
object Vorschaubild {
    /** Decodes an image honouring the EXIF orientation; the longest edge is capped at 4096 px. */
    fun dekodieren(daten: ByteArray, maxKante: Int = 4096): Bitmap? = try {
        ImageDecoder.decodeBitmap(ImageDecoder.createSource(ByteBuffer.wrap(daten))) { d, info, _ ->
            d.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            val g = info.size
            val kante = max(g.width, g.height)
            if (kante > maxKante) {
                val m = maxKante.toFloat() / kante
                d.setTargetSize(max(1, (g.width * m).roundToInt()), max(1, (g.height * m).roundToInt()))
            }
        }
    } catch (_: Exception) {
        BitmapFactory.decodeByteArray(daten, 0, daten.size)
    }

    fun erzeugen(bild: Bitmap): String? {
        var kante = 48f
        while (kante >= 16f) {
            val m = kante / max(bild.width, bild.height)
            val klein = Bitmap.createScaledBitmap(bild, max(1, (bild.width * m).roundToInt()), max(1, (bild.height * m).roundToInt()), true)
            val d = ByteArrayOutputStream().also { klein.compress(Bitmap.CompressFormat.JPEG, 50, it) }.toByteArray()
            val url = "data:image/jpeg;base64," + Base64.encodeToString(d, Base64.NO_WRAP)
            if (url.length <= 12_000) return url
            kante /= 2
        }
        return null
    }

    fun bild(dataUrl: String?): Bitmap? {
        val u = dataUrl ?: return null
        val komma = u.indexOf(',')
        if (komma < 0) return null
        val d = try {
            Base64.decode(u.substring(komma + 1), Base64.DEFAULT)
        } catch (_: IllegalArgumentException) {
            return null
        }
        return BitmapFactory.decodeByteArray(d, 0, d.size)
    }
}

/** Message bubble. */
@Composable
fun Blase(n: NachrichtAnsicht, gruppe: Boolean, modell: ChatModell, onAbsender: (String) -> Unit = {}) {
    val bereich = rememberCoroutineScope()
    val vordergrund = if (n.eigen) Farbe.knopfText else Farbe.text
    val form = RoundedCornerShape(Tokens.RADIUS_KARTE.dp)
    val anzeige = Sendeanzeige.von(n)
    Column(
        Modifier.fillMaxWidth().padding(start = if (n.eigen) 40.dp else 0.dp, end = if (n.eigen) 0.dp else 40.dp),
        horizontalAlignment = if (n.eigen) Alignment.End else Alignment.Start,
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        if (gruppe && !n.eigen) {
            // Tapping the name offers the contact action (AE-28); not for blocked or former members.
            val angebot = modell.absenderAktion(n)
            FlowRow(
                if (angebot == null) Modifier else {
                    Modifier.clickable(onClickLabel = angebot.text) { n.absenderIdentitaet?.let(onAbsender) }
                        .heightIn(min = 32.dp).testTag("absender")
                },
                horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp),
                itemVerticalAlignment = Alignment.CenterVertically,
            ) {
                Text(n.absender ?: "Unbekannt", style = Schrift.info.copy(fontSize = 13.sp, fontWeight = FontWeight.SemiBold), color = Farbe.text)
                if (n.absenderMarke.isNotEmpty()) Marke(n.absenderMarke)
                n.absenderWarnung?.let { Marke(it, Markenton.GEFAHR) }
            }
        }
        var menue by remember { mutableStateOf(false) }
        var loeschenFrage by remember { mutableStateOf(false) }
        val kontext = LocalContext.current
        // AE-20: own messages get a long-press menu (copy, delete for everyone); text selection
        // would swallow the long press, so copying moves into the menu there.
        val lang = if (n.eigen && !ChatModell.istVorlaeufig(n)) {
            Modifier.combinedClickable(onClick = {}, onLongClick = { menue = true }, onLongClickLabel = "Nachricht bearbeiten")
                .testTag("blase-eigen")
        } else {
            Modifier
        }
        // AE-23: pulses until the server has the message.
        Box(Modifier.pulsieren(anzeige?.pulsiert == true)) {
            Column(
                Modifier.clip(form).then(lang).background(if (n.eigen) Farbe.knopf else Farbe.flaeche, form)
                    .border(1.dp, if (n.eigen) Color.Transparent else Farbe.rand, form)
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                when {
                    n.einmal -> EinmalBlase(n) { bereich.launch { modell.einmalOeffnen(n) } }
                    n.unbekannt -> Text(
                        "Diese Nachricht stammt aus einer neueren App-Version. Bitte aktualisiere mmd. chat.",
                        style = Schrift.text.copy(fontStyle = FontStyle.Italic), color = vordergrund,
                    )
                    else -> {
                        n.datei?.let { d -> d.dauer?.let { SprachAnhang(n, it.toInt(), modell) } ?: Anhang(n, d, modell) }
                        if (n.text.isNotEmpty()) {
                            if (n.eigen) {
                                Text(Verlinkt.text(n.text), style = Schrift.text, color = vordergrund)
                            } else {
                                SelectionContainer {
                                    Text(Verlinkt.text(n.text), style = Schrift.text, color = vordergrund)
                                }
                            }
                        }
                    }
                }
            }
            DropdownMenu(menue, { menue = false }) {
                if (n.text.isNotEmpty() && !n.einmal) {
                    DropdownMenuItem({ Text("Text kopieren") }, {
                        menue = false
                        (kontext.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager)
                            ?.setPrimaryClip(ClipData.newPlainText("Nachricht", n.text))
                    })
                }
                DropdownMenuItem(
                    { Text("Für alle löschen", color = Farbe.gefahr) },
                    { menue = false; loeschenFrage = true },
                    Modifier.testTag("fuer-alle-loeschen"),
                )
            }
        }
        if (loeschenFrage) {
            Rueckfrage(
                "Nachricht für alle löschen?",
                if (gruppe) "Die Nachricht wird bei dir und bei allen Mitgliedern gelöscht." else "Die Nachricht wird bei dir und bei deinem Kontakt gelöscht.",
                bestaetigen = "Für alle löschen",
                onSchliessen = { loeschenFrage = false },
            ) { bereich.launch { modell.fuerAlleLoeschen(n) } }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(meta(n), style = Schrift.info.copy(fontSize = 12.sp), color = Farbe.leise)
            anzeige?.let { Haken(it) }
        }
        if (anzeige == Sendeanzeige.FEHLER) {
            TextKnopf("Erneut senden", Modifier.testTag("erneut-senden")) { bereich.launch { modell.erneutSenden(n) } }
        }
    }
}

/** Send state of an own message (AE-23): clock, one tick (sent), two ticks (read) or an error. */
@Composable
fun Haken(anzeige: Sendeanzeige) {
    val f = Farbe
    val (symbol, farbe) = when (anzeige) {
        Sendeanzeige.SENDET -> Icons.Outlined.Schedule to f.leise
        Sendeanzeige.GESENDET -> Icons.Outlined.Done to f.leise
        Sendeanzeige.GELESEN -> Icons.Outlined.DoneAll to f.gut
        Sendeanzeige.FEHLER -> Icons.Outlined.ErrorOutline to f.gefahr
    }
    Row(
        Modifier.testTag("sendestatus").clearAndSetSemantics { contentDescription = anzeige.text },
        horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(symbol, contentDescription = null, tint = farbe, modifier = Modifier.size(15.dp))
        if (anzeige == Sendeanzeige.FEHLER) Text(anzeige.text, style = Schrift.info.copy(fontSize = 12.sp), color = farbe)
    }
}

private fun meta(n: NachrichtAnsicht): String {
    val teile = mutableListOf(Zeit.uhr(n.zeitMs))
    if (n.loeschtInMs > 0u) teile += restText(n.loeschtInMs)
    return teile.joinToString(" · ")
}

/** Image/file inside a bubble (port of teile/Anhang.svelte). */
@Composable
fun Anhang(n: NachrichtAnsicht, d: DateiAnsicht, modell: ChatModell) {
    val c = LocalContext.current
    val bereich = rememberCoroutineScope()
    val istBild = Texte.istBild(d.typ)
    var bild by remember(n.id) { mutableStateOf<ImageBitmap?>(null) }
    var bildLaedt by remember(n.id) { mutableStateOf(false) }
    var laedt by remember { mutableStateOf(false) }
    var fehler by remember { mutableStateOf<String?>(null) }
    var export by remember { mutableStateOf<ByteArray?>(null) }
    val vorschau = remember(d.vorschau) { Vorschaubild.bild(d.vorschau)?.asImageBitmap() }
    val speichern = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument(d.typ.ifEmpty { "application/octet-stream" })) { uri ->
        val daten = export
        export = null
        if (uri != null && daten != null) {
            bereich.launch {
                val ok = withContext(Dispatchers.IO) { versuch { c.contentResolver.openOutputStream(uri)?.use { it.write(daten) } } != null }
                if (!ok) fehler = "Die Datei konnte nicht gespeichert werden."
            }
        }
    }
    LaunchedEffect(n.id) {
        if (!istBild || bild != null) return@LaunchedEffect
        bildLaedt = true
        val daten = versuch { modell.dateiLaden(n) }
        bild = daten?.let { withContext(Dispatchers.Default) { Vorschaubild.dekodieren(it, 1600)?.asImageBitmap() } }
        bildLaedt = false
    }
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        if (istBild) {
            Box(
                Modifier.widthIn(max = 240.dp).heightIn(max = 320.dp).clip(formFeld).pulsieren(bildLaedt)
                    .semantics { contentDescription = if (bildLaedt) "${d.name}, Bild wird geladen" else d.name },
                contentAlignment = Alignment.Center,
            ) {
                val b = bild
                when {
                    b != null -> Image(b, contentDescription = null, contentScale = ContentScale.Fit)
                    vorschau != null -> Image(vorschau, contentDescription = null, contentScale = ContentScale.Fit, modifier = Modifier.widthIn(min = 160.dp).blur(8.dp))
                    else -> Box(Modifier.size(width = 200.dp, height = 120.dp).background(Farbe.rand))
                }
            }
        }
        val vordergrund = if (n.eigen) Farbe.knopfText else Farbe.text
        val klein = Schrift.info.copy(fontSize = 13.sp)
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(if (istBild) Icons.Outlined.Image else Icons.Outlined.Description, contentDescription = null, tint = vordergrund, modifier = Modifier.size(16.dp))
            Text(d.name, style = klein, color = vordergrund, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
            Text(Texte.groesse(d.groesse.toLong()), style = klein, color = if (n.eigen) vordergrund.copy(alpha = 0.75f) else Farbe.leise)
            if (laedt) {
                CircularProgressIndicator(Modifier.size(14.dp), strokeWidth = 2.dp, color = vordergrund)
                Text("Lädt …", style = klein, color = vordergrund)
            } else {
                Text(
                    "Speichern",
                    style = klein.copy(fontWeight = FontWeight.SemiBold, textDecoration = TextDecoration.Underline),
                    color = vordergrund,
                    modifier = Modifier.clickable {
                        bereich.launch {
                            laedt = true
                            fehler = null
                            try {
                                export = modell.dateiLaden(n)
                                speichern.launch(d.name)
                            } catch (e: CancellationException) {
                                throw e
                            } catch (e: Exception) {
                                fehler = Fehlertext.von(e, "Die Datei konnte nicht geladen werden.")
                            } finally {
                                laedt = false
                            }
                        }
                    }.padding(vertical = 4.dp),
                )
            }
        }
        Fehlerzeile(fehler)
    }
}
