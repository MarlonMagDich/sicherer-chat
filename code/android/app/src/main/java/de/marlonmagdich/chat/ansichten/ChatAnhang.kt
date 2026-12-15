package de.marlonmagdich.chat.ansichten

import android.content.Context
import android.graphics.Bitmap
import android.net.Uri
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.platform.LocalContext
import de.marlonmagdich.chat.logik.ChatModell
import de.marlonmagdich.chat.logik.Texte
import de.marlonmagdich.chat.logik.versuch
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream

/** Attachment actions of the composer (picker, send). */
class AnhangWahl(val bild: () -> Unit, val datei: () -> Unit)

/** Pickers for images and files of one chat; results are sent through [modell]. */
@Composable
fun rememberAnhangWahl(modell: ChatModell): AnhangWahl {
    val c = LocalContext.current
    val bereich = rememberCoroutineScope()
    val fotoWahl = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri != null) bereich.launch { bildSenden(c, modell, uri) }
    }
    val dateiWahl = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) bereich.launch { dateiSenden(c, modell, uri) }
    }
    return AnhangWahl(
        bild = { fotoWahl.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) },
        datei = { dateiWahl.launch(arrayOf("*/*")) },
    )
}

/** Size and display name of a picked document. */
internal fun dateiInfo(c: Context, uri: Uri): Pair<String?, Long?> = try {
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
