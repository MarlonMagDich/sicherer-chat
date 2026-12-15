package de.marlonmagdich.chat.ansichten

import android.content.Context
import android.graphics.Bitmap
import android.net.Uri
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.gestaltung.MitLadeAnzeige
import de.marlonmagdich.chat.gestaltung.Schrift
import de.marlonmagdich.chat.gestaltung.Seite
import de.marlonmagdich.chat.gestaltung.Tokens
import de.marlonmagdich.chat.logik.AppModell
import de.marlonmagdich.chat.logik.ChatModell
import de.marlonmagdich.chat.logik.Texte
import de.marlonmagdich.chat.logik.Zeit
import de.marlonmagdich.chat.logik.versuch
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.klient.Klient
import java.io.ByteArrayOutputStream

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
    // A screenshot here concerns this chat only (AE-20).
    DisposableEffect(gruppe, modell.titel) {
        app.sicht.chatOffen(gruppe, modell.titel, modell.istGruppe)
        onDispose { app.sicht.chatZu(gruppe) }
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
        // Löschdauer of this chat; the gear opens the setting (AE-20).
        Row(
            Modifier.fillMaxWidth().background(Farbe.kopf).clickable { regelOffen = true }
                .padding(vertical = 10.dp, horizontal = Tokens.Abstand.M.dp).testTag("regel")
                .semantics(mergeDescendants = true) { contentDescription = "${modell.regelKnopf}, Einstellung öffnen" },
            horizontalArrangement = Arrangement.Center,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            // weight(fill = false): long rules wrap instead of pushing the text off screen.
            Text(
                modell.regelKnopf, Modifier.weight(1f, fill = false),
                style = Schrift.info.copy(fontSize = 13.sp), color = Farbe.leise, textAlign = TextAlign.Center,
            )
            Icon(Icons.Outlined.Settings, null, Modifier.padding(start = 6.dp).size(16.dp).testTag("regel-zahnrad"), tint = Farbe.leise)
        }
        // AE-20: all warnings at the chat top (they no longer scroll away with the messages).
        WarnBanner(modell.warnungen)
        Box(Modifier.fillMaxWidth().background(Farbe.kopf).padding(horizontal = Tokens.Abstand.M.dp)) {
            ChatWarnungen(app, modell)
        }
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
                            if (n.system) Systemzeile(n.text) else Blase(n, modell.istGruppe, modell)
                        }
                    }
                }
            }
        }
        ChatEingabe(modell, onBild = {
            fotoWahl.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
        }, onDatei = { dateiWahl.launch(arrayOf("*/*")) })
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
