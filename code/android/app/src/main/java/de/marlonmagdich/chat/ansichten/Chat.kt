package de.marlonmagdich.chat.ansichten

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.net.Uri
import android.provider.OpenableColumns
import android.util.Base64
import android.webkit.MimeTypeMap
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowCircleUp
import androidx.compose.material.icons.filled.LooksOne
import androidx.compose.material.icons.outlined.AttachFile
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.Info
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
import androidx.compose.runtime.DisposableEffect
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
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withLink
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import de.marlonmagdich.chat.gestaltung.Blatt
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.gestaltung.Fehlerzeile
import de.marlonmagdich.chat.gestaltung.Fliesstext
import de.marlonmagdich.chat.gestaltung.Knopf
import de.marlonmagdich.chat.gestaltung.Knopfart
import de.marlonmagdich.chat.gestaltung.Marke
import de.marlonmagdich.chat.gestaltung.Markenton
import de.marlonmagdich.chat.gestaltung.MitLadeAnzeige
import de.marlonmagdich.chat.gestaltung.Schrift
import de.marlonmagdich.chat.gestaltung.Seite
import de.marlonmagdich.chat.gestaltung.Tokens
import de.marlonmagdich.chat.gestaltung.formFeld
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.ChatModell
import de.marlonmagdich.chat.logik.Fehlertext
import de.marlonmagdich.chat.logik.Texte
import de.marlonmagdich.chat.logik.Zeit
import de.marlonmagdich.chat.logik.versuch
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.klient.DateiAnsicht
import uniffi.klient.Klient
import uniffi.klient.NachrichtAnsicht
import uniffi.klient.Regel
import uniffi.klient.dauerText
import uniffi.klient.regelWahlNachAnsehen
import uniffi.klient.regelWahlUngesehen
import uniffi.klient.restText
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import kotlin.math.max
import kotlin.math.roundToInt

/** One chat (port of Chat.svelte) incl. attachments, self-destruct rule and one-time messages. */
@Composable
fun ChatAnsicht(app: AppModell, k: Klient, gruppe: String) {
    val modell = remember(k, gruppe) { ChatModell(k, gruppe) }
    val nav = LokaleNavigation.current
    val c = LocalContext.current
    val bereich = rememberCoroutineScope()
    var regelOffen by remember { mutableStateOf(false) }
    val startStand = remember { app.chatStand }
    LaunchedEffect(modell) { modell.abholen() }
    LaunchedEffect(app.chatStand) {
        if (app.chatStand != startStand && app.zuletztGeaenderterChat == gruppe) modell.laden()
    }
    // Leaving the screen while a one-time message is open closes (deletes) it, as on iOS.
    DisposableEffect(modell) {
        onDispose { if (modell.offen != null) CoroutineScope(Dispatchers.Main).launch { modell.einmalSchliessen() } }
    }

    val offen = modell.offen
    if (offen != null) {
        EinmalAnsicht(offen.second) { bereich.launch { modell.einmalSchliessen() } }
        return
    }
    if (regelOffen) {
        RegelBogen(modell) { regelOffen = false }
        return
    }

    val fotoWahl = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri != null) bereich.launch { bildSenden(c, modell, uri) }
    }
    val dateiWahl = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) bereich.launch { dateiSenden(c, modell, uri) }
    }
    val liste = rememberLazyListState()
    val letzte = modell.nachrichten.lastOrNull()?.id
    LaunchedEffect(letzte) {
        // Index 0 is the banner item, messages follow.
        if (letzte != null) liste.animateScrollToItem(modell.nachrichten.size)
    }

    Column(Modifier.fillMaxSize().background(Farbe.hintergrund)) {
        Kopfzeile(modell.titel) {
            if (modell.istGruppe) {
                TextKnopf("Gruppeninfo", Modifier.testTag("gruppeninfo")) { nav.zu(Ziel.Gruppe(gruppe)) }
            } else {
                IconButton({ nav.zu(Ziel.Kontakt(gruppe)) }, Modifier.testTag("kontakt-info")) {
                    Icon(Icons.Outlined.Info, contentDescription = "Kontakt", tint = Farbe.akzent)
                }
            }
        }
        Text(
            modell.regelKnopf,
            style = Schrift.info.copy(fontSize = 13.sp),
            color = Farbe.leise,
            textAlign = TextAlign.Center,
            modifier = Modifier.fillMaxWidth().background(Farbe.kopf).clickable { regelOffen = true }
                .padding(vertical = 10.dp).testTag("regel"),
        )
        MitLadeAnzeige(
            modell.istLaden && modell.nachrichten.isEmpty(), Modifier.weight(1f).fillMaxWidth(),
            text = "Nachrichten werden geladen …",
        ) {
            Seite {
                LazyColumn(
                    Modifier.fillMaxSize().testTag("nachrichten"),
                    state = liste,
                    contentPadding = PaddingValues(Tokens.Abstand.M.dp),
                    verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp),
                ) {
                    item(key = "banner") { Banner(app, modell) }
                    if (modell.nachrichten.isEmpty()) {
                        item(key = "leer") {
                            Text(
                                "Noch keine Nachrichten. Schreib die erste.", style = Schrift.text, color = Farbe.leise,
                                textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth().padding(top = Tokens.Abstand.XL.dp),
                            )
                        }
                    }
                    itemsIndexed(modell.nachrichten, key = { _, n -> n.id }) { i, n ->
                        Column(verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp)) {
                            val trenner = Zeit.trenner(n.zeitMs)
                            if (i == 0 || Zeit.trenner(modell.nachrichten[i - 1].zeitMs) != trenner) {
                                Text(
                                    trenner, style = Schrift.info.copy(fontSize = 13.sp, fontWeight = FontWeight.SemiBold),
                                    color = Farbe.leise, textAlign = TextAlign.Center,
                                    modifier = Modifier.fillMaxWidth().padding(vertical = Tokens.Abstand.XS.dp),
                                )
                            }
                            Blase(n, modell.istGruppe, modell)
                        }
                    }
                }
            }
        }
        EingabeLeiste(modell, onBild = {
            fotoWahl.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
        }, onDatei = { dateiWahl.launch(arrayOf("*/*")) })
    }
}

@Composable
private fun Banner(app: AppModell, modell: ChatModell) {
    val bereich = rememberCoroutineScope()
    Column(verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp)) {
        if (modell.schluesselGeaendert) {
            WarnKarte {
                Kartentitel("Schlüssel geändert")
                Fliesstext("Die Schlüssel von ${modell.titel} haben sich geändert. Der Chat ist pausiert, bis du die Änderung bestätigst. Vergleiche danach am besten die Sicherheitsnummer erneut.")
                Knopf("Bestätigen") { bereich.launch { modell.schluesselBestaetigen() } }
            }
        }
        modell.kontakt?.let { k -> if (k.neuesGeraet) NeuesGeraetHinweis(app, k.name, k.gruppe) }
        if (modell.gestoert) {
            WarnKarte {
                Kartentitel(if (modell.istGruppe) "Gruppe gestört" else "Chat gestört")
                Fliesstext(
                    if (modell.istGruppe) {
                        "Diese Gruppe ist gestört: Ein Mitglied hat einen ungültigen Schlüsselwechsel gesendet. Lege eine neue Gruppe ohne dieses Mitglied an."
                    } else {
                        "Dieser Chat ist gestört: Ein Gerät in diesem Chat hat einen ungültigen Schlüsselwechsel gesendet. Lösche den Kontakt und füge ihn neu hinzu, wenn du ihm weiter vertraust."
                    },
                )
            }
        }
    }
}

@Composable
private fun EingabeLeiste(modell: ChatModell, onBild: () -> Unit, onDatei: () -> Unit) {
    val bereich = rememberCoroutineScope()
    var menue by remember { mutableStateOf(false) }
    Column(
        Modifier.fillMaxWidth().background(Farbe.kopf).imePadding()
            .padding(horizontal = Tokens.Abstand.M.dp, vertical = Tokens.Abstand.S.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Fehlerzeile(modell.fehler)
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
                    DropdownMenuItem(text = { Text("Bild", color = Farbe.text) }, onClick = { menue = false; onBild() })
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
            // Icon instead of a text button so the field keeps its width on small phones.
            IconButton(
                { bereich.launch { modell.senden() } },
                Modifier.size(Tokens.TIPPFLAECHE.dp).testTag("senden"),
                enabled = modell.sendenMoeglich,
            ) {
                if (modell.sendet) {
                    CircularProgressIndicator(Modifier.size(18.dp).semantics { contentDescription = "Wird gesendet" }, strokeWidth = 2.dp, color = Farbe.text)
                } else {
                    Icon(
                        Icons.Filled.ArrowCircleUp, contentDescription = "Senden",
                        tint = if (modell.sendenMoeglich) Farbe.akzent else Farbe.leise, modifier = Modifier.size(32.dp),
                    )
                }
            }
        }
    }
}

/** Size and display name of a picked document. */
private fun dateiInfo(c: Context, uri: Uri): Pair<String?, Long?> = try {
    c.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { z ->
        if (!z.moveToFirst()) return@use null to null
        val n = z.getColumnIndex(OpenableColumns.DISPLAY_NAME).takeIf { it >= 0 }?.let { z.getString(it) }
        val g = z.getColumnIndex(OpenableColumns.SIZE).takeIf { it >= 0 && !z.isNull(it) }?.let { z.getLong(it) }
        n to g
    } ?: (null to null)
} catch (_: Exception) {
    null to null
}

private suspend fun lesen(c: Context, modell: ChatModell, uri: Uri): ByteArray? {
    val groesse = dateiInfo(c, uri).second
    if (groesse != null) {
        Texte.dateiPruefen(groesse)?.let {
            modell.fehler = it
            return null
        }
    }
    val daten = withContext(Dispatchers.IO) { versuch { c.contentResolver.openInputStream(uri)?.use { it.readBytes() } } }
    if (daten == null) modell.fehler = "Die Datei konnte nicht gelesen werden."
    return daten
}

/** Image from the photo picker: re-encoded as JPEG (drops metadata such as the GPS position). */
private suspend fun bildSenden(c: Context, modell: ChatModell, uri: Uri) {
    val daten = lesen(c, modell, uri) ?: return
    val typ = c.contentResolver.getType(uri) ?: "image/jpeg"
    val (jpeg, vorschau) = withContext(Dispatchers.Default) {
        val bild = Vorschaubild.dekodieren(daten)
        val j = bild?.let { b -> ByteArrayOutputStream().also { b.compress(Bitmap.CompressFormat.JPEG, 85, it) }.toByteArray() }
        j to bild?.let { Vorschaubild.erzeugen(it) }
    }
    val endung = MimeTypeMap.getSingleton().getExtensionFromMimeType(typ) ?: "jpg"
    modell.dateiSenden(
        if (jpeg != null) "bild.jpg" else "bild.$endung",
        if (jpeg != null) "image/jpeg" else typ,
        jpeg ?: daten,
        vorschau,
    )
}

/** Any file from the document picker. */
private suspend fun dateiSenden(c: Context, modell: ChatModell, uri: Uri) {
    val daten = lesen(c, modell, uri) ?: return
    val name = dateiInfo(c, uri).first ?: uri.lastPathSegment ?: "datei"
    val typ = c.contentResolver.getType(uri)
        ?: MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase())
        ?: "application/octet-stream"
    val vorschau = if (Texte.istBild(typ)) withContext(Dispatchers.Default) { Vorschaubild.dekodieren(daten)?.let { Vorschaubild.erzeugen(it) } } else null
    modell.dateiSenden(name, typ, daten, vorschau)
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
fun Blase(n: NachrichtAnsicht, gruppe: Boolean, modell: ChatModell) {
    val bereich = rememberCoroutineScope()
    val vordergrund = if (n.eigen) Farbe.knopfText else Farbe.text
    val form = RoundedCornerShape(Tokens.RADIUS_KARTE.dp)
    Column(
        Modifier.fillMaxWidth().padding(start = if (n.eigen) 40.dp else 0.dp, end = if (n.eigen) 0.dp else 40.dp),
        horizontalAlignment = if (n.eigen) Alignment.End else Alignment.Start,
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        if (gruppe && !n.eigen) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(n.absender ?: "Unbekannt", style = Schrift.info.copy(fontSize = 13.sp, fontWeight = FontWeight.SemiBold), color = Farbe.text)
                if (n.absenderMarke.isNotEmpty()) Marke(n.absenderMarke)
                n.absenderWarnung?.let { Marke(it, Markenton.GEFAHR) }
            }
        }
        Column(
            Modifier.background(if (n.eigen) Farbe.knopf else Farbe.flaeche, form)
                .border(1.dp, if (n.eigen) Color.Transparent else Farbe.rand, form)
                .padding(horizontal = 12.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            when {
                n.einmal -> EinmalBlase(n) { bereich.launch { modell.einmalOeffnen(n) } }
                n.unbekannt -> Text(
                    "Diese Nachricht stammt aus einer neueren App-Version. Bitte aktualisiere Sicherer Chat.",
                    style = Schrift.text.copy(fontStyle = FontStyle.Italic), color = vordergrund,
                )
                else -> {
                    n.datei?.let { Anhang(n, it, modell) }
                    if (n.text.isNotEmpty()) {
                        SelectionContainer {
                            Text(Verlinkt.text(n.text), style = Schrift.text, color = vordergrund)
                        }
                    }
                }
            }
        }
        Text(meta(n), style = Schrift.info.copy(fontSize = 12.sp), color = Farbe.leise)
    }
}

private fun meta(n: NachrichtAnsicht): String {
    val teile = mutableListOf(Zeit.uhr(n.zeitMs))
    if (n.eigen) n.zustand?.let { teile += Texte.zustellung(it) }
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
                Modifier.widthIn(max = 240.dp).heightIn(max = 320.dp).clip(formFeld).semantics { contentDescription = d.name },
                contentAlignment = Alignment.Center,
            ) {
                val b = bild
                when {
                    b != null -> Image(b, contentDescription = null, contentScale = ContentScale.Fit)
                    vorschau != null -> Image(vorschau, contentDescription = null, contentScale = ContentScale.Fit, modifier = Modifier.widthIn(min = 160.dp).blur(8.dp))
                    else -> Box(Modifier.size(width = 200.dp, height = 120.dp).background(Farbe.rand))
                }
                if (bildLaedt) {
                    CircularProgressIndicator(
                        Modifier.size(24.dp).semantics { contentDescription = "Bild wird geladen" },
                        strokeWidth = 2.dp, color = Farbe.text,
                    )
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

/** Self-destruct rule of this chat (iOS sheet → full screen). */
@Composable
fun RegelBogen(modell: ChatModell, schliessen: () -> Unit) {
    val bereich = rememberCoroutineScope()
    val start = remember { modell.regel ?: modell.standardRegel ?: Regel(86_400_000u, 345_600_000u) }
    var nachAnsehen by remember { mutableStateOf(start.nachAnsehen) }
    var ungesehen by remember { mutableStateOf(start.ungesehen) }
    var fehler by remember { mutableStateOf<String?>(null) }
    BackHandler(onBack = schliessen)
    Column(Modifier.fillMaxSize().background(Farbe.hintergrund)) {
        BogenKopf("Selbstlöschung für diesen Chat", "Abbrechen", "regel-abbrechen", schliessen)
        Blatt {
            Fliesstext(
                if (modell.istGruppe) {
                    "Gilt für alle Mitglieder und wird verschlüsselt an die Gruppe übertragen."
                } else {
                    "Gilt für euch beide und wird verschlüsselt an ${modell.titel.ifEmpty { "deinen Kontakt" }} übertragen."
                },
                leise = true, klein = true,
            )
            Menueauswahl(
                "Nach dem Lesen löschen nach",
                Texte.wahl(regelWahlNachAnsehen(), nachAnsehen).map { it to dauerText(it) },
                nachAnsehen, tag = "regel-nach-ansehen",
            ) { nachAnsehen = it }
            Menueauswahl(
                "Ungelesen löschen nach",
                Texte.wahl(regelWahlUngesehen(), ungesehen).map { it to dauerText(it) },
                ungesehen, tag = "regel-ungesehen",
            ) { ungesehen = it }
            Knopf("Speichern", Modifier.testTag("regel-speichern")) {
                bereich.launch {
                    if (modell.regelSetzen(Regel(nachAnsehen, ungesehen))) schliessen() else fehler = "Das hat nicht geklappt."
                }
            }
            if (modell.regel != null) {
                Knopf("Standard verwenden", art = Knopfart.ZWEIT) {
                    bereich.launch { if (modell.regelSetzen(null)) schliessen() else fehler = "Das hat nicht geklappt." }
                }
            }
            Fehlerzeile(fehler)
        }
    }
}

