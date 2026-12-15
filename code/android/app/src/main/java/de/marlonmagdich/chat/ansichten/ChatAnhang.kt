package de.marlonmagdich.chat.ansichten

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.net.Uri
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import de.marlonmagdich.chat.gestaltung.Blatt
import de.marlonmagdich.chat.gestaltung.Farbe
import de.marlonmagdich.chat.gestaltung.Fehlerzeile
import de.marlonmagdich.chat.gestaltung.Fliesstext
import de.marlonmagdich.chat.gestaltung.Knopf
import de.marlonmagdich.chat.gestaltung.Schrift
import de.marlonmagdich.chat.gestaltung.Tokens
import de.marlonmagdich.chat.logik.Auswahlanhang
import de.marlonmagdich.chat.logik.ChatModell
import de.marlonmagdich.chat.logik.Texte
import de.marlonmagdich.chat.logik.versuch
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.UUID

/** Most images per pick (the klient core also caps a send at 20 attachments and 25 MB). */
const val MAX_BILDAUSWAHL = 20

/** Attachment actions of the composer (pickers; results go to the preview). */
class AnhangWahl(val bild: () -> Unit, val datei: () -> Unit, val kamera: (() -> Unit)?)

/** Pickers for images (several, AE-21), camera and files of one chat; results open the preview. */
@Composable
fun rememberAnhangWahl(modell: ChatModell): AnhangWahl {
    val c = LocalContext.current
    val bereich = rememberCoroutineScope()
    // Camera (AE-21): the camera app writes into cache/kamera/ through our FileProvider; the file
    // is read into memory and deleted right away (also on cancel), no gallery copy.
    var fotoPfad by rememberSaveable { mutableStateOf<String?>(null) }
    val kamera = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { ok ->
        val datei = fotoPfad?.let(::File)
        fotoPfad = null
        bereich.launch {
            val daten = if (ok && datei != null) withContext(Dispatchers.IO) { versuch { datei.readBytes() } } else null
            Kamerafoto.loeschen(datei)
            if (daten != null && daten.isNotEmpty()) modell.vorschauOeffnen(listOf(Anhangaufbereitung.bild(daten)))
            else if (ok) modell.fehler = "Das Foto konnte nicht gelesen werden."
        }
    }
    fun kameraStarten() {
        val f = Kamerafoto.neu(c)
        fotoPfad = f.path
        try {
            kamera.launch(FileProvider.getUriForFile(c, "${c.packageName}.dateien", f))
        } catch (_: Exception) {
            Kamerafoto.loeschen(f)
            fotoPfad = null
            modell.fehler = "Die Kamera konnte nicht geöffnet werden."
        }
    }
    // The manifest declares CAMERA (QR scanner), so the camera intent needs the permission too.
    val erlaubnis = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ja ->
        if (ja) kameraStarten() else modell.fehler = "Ohne Kamerazugriff kann kein Foto aufgenommen werden. Du kannst ihn in den Systemeinstellungen erlauben."
    }
    val kameraDa = remember { c.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY) }
    val fotoWahl = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(MAX_BILDAUSWAHL)) { uris ->
        if (uris.isNotEmpty()) bereich.launch { modell.vorschauOeffnen(Anhangaufbereitung.bilder(c, modell, uris)) }
    }
    val dateiWahl = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) bereich.launch { Anhangaufbereitung.datei(c, modell, uri)?.let { modell.vorschauOeffnen(listOf(it)) } }
    }
    return AnhangWahl(
        bild = { fotoWahl.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) },
        datei = { dateiWahl.launch(arrayOf("*/*")) },
        kamera = if (!kameraDa) null else {
            {
                if (ContextCompat.checkSelfPermission(c, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) kameraStarten()
                else erlaubnis.launch(Manifest.permission.CAMERA)
            }
        },
    )
}

/** Temporary camera photo in `cache/kamera/` (the only FileProvider path). */
object Kamerafoto {
    fun ordner(c: Context) = File(c.cacheDir, "kamera")

    /** New empty target file; leftovers of an earlier run (process death) are wiped first. */
    fun neu(c: Context): File {
        val o = ordner(c)
        o.listFiles()?.forEach { loeschen(it) }
        o.mkdirs()
        return File(o, "foto-${UUID.randomUUID()}.jpg")
    }

    /** Overwrites and deletes [datei] (no plaintext photo left in the cache). */
    fun loeschen(datei: File?) {
        if (datei == null || !datei.exists()) return
        try {
            val n = datei.length()
            java.io.RandomAccessFile(datei, "rw").use { r ->
                val null64 = ByteArray(64 * 1024)
                var rest = n
                while (rest > 0) {
                    val k = minOf(rest, null64.size.toLong()).toInt()
                    r.write(null64, 0, k)
                    rest -= k
                }
            }
        } catch (_: Exception) {
        }
        datei.delete()
    }
}

/** Turns picked content into preview attachments (AE-21). */
object Anhangaufbereitung {
    /** Reading stops once this much was read (several 25 MB files would exhaust memory). */
    private const val LESEGRENZE = 3 * Texte.MAX_DATEI

    /** Size and display name of a picked document. */
    fun dateiInfo(c: Context, uri: Uri): Pair<String?, Long?> = try {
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

    /** Image re-encoded as JPEG (drops metadata such as the GPS position), with thumbnail. */
    suspend fun bild(daten: ByteArray, typ: String = "image/jpeg"): Auswahlanhang {
        val (jpeg, vorschau) = withContext(Dispatchers.Default) {
            val bild = Vorschaubild.dekodieren(daten)
            val j = bild?.let { b -> ByteArrayOutputStream().also { b.compress(Bitmap.CompressFormat.JPEG, 85, it) }.toByteArray() }
            j to bild?.let { Vorschaubild.erzeugen(it) }
        }
        val endung = MimeTypeMap.getSingleton().getExtensionFromMimeType(typ) ?: "jpg"
        return if (jpeg != null) Auswahlanhang("bild.jpg", "image/jpeg", jpeg, vorschau) else Auswahlanhang("bild.$endung", typ, daten, vorschau)
    }

    suspend fun bilder(c: Context, modell: ChatModell, uris: List<Uri>): List<Auswahlanhang> {
        val ergebnis = mutableListOf<Auswahlanhang>()
        var gelesen = 0L
        for (uri in uris) {
            if (gelesen > LESEGRENZE) {
                modell.fehler = "Nicht alle Bilder wurden übernommen: Erlaubt sind höchstens 25 MB pro Sendung."
                break
            }
            val daten = lesen(c, modell, uri) ?: continue
            val a = bild(daten, c.contentResolver.getType(uri) ?: "image/jpeg")
            gelesen += a.groesse
            ergebnis += a
        }
        return ergebnis
    }

    /** Any file from the document picker. */
    suspend fun datei(c: Context, modell: ChatModell, uri: Uri): Auswahlanhang? {
        val daten = lesen(c, modell, uri) ?: return null
        val name = dateiInfo(c, uri).first ?: uri.lastPathSegment ?: "datei"
        val typ = c.contentResolver.getType(uri)
            ?: MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase())
            ?: "application/octet-stream"
        val vorschau = if (Texte.istBild(typ)) withContext(Dispatchers.Default) { Vorschaubild.dekodieren(daten)?.let { Vorschaubild.erzeugen(it) } } else null
        return Auswahlanhang(name, typ, daten, vorschau)
    }
}

/** Preview before sending (R-35): the picked images, remove single ones, einmal toggle, caption. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun AnhangVorschau(modell: ChatModell) {
    val bereich = rememberCoroutineScope()
    val a = modell.auswahl ?: return
    val abbrechen = { if (!modell.sendet) modell.auswahlVerwerfen() }
    BackHandler(onBack = abbrechen)
    Column(Modifier.fillMaxSize().background(Farbe.hintergrund).testTag("vorschau")) {
        BogenKopf("Vorschau", "Abbrechen", "auswahl-abbrechen", abbrechen)
        Blatt {
            FlowRow(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp),
                verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp),
                maxItemsInEachRow = 3,
            ) {
                a.anhaenge.forEach { anhang ->
                    Vorschaukachel(anhang, Modifier.weight(1f)) { modell.auswahl = modell.auswahl?.ohne(anhang.id) }
                }
                // Keep the last row's tiles the same width as the others.
                repeat((3 - a.anhaenge.size % 3) % 3) { Box(Modifier.weight(1f)) }
            }
            Fliesstext(a.zusammenfassung, Modifier.testTag("auswahl-summe"), leise = true, klein = true)
            if (a.anhaenge.isNotEmpty()) a.problem?.let { Fliesstext(it, Modifier.testTag("auswahl-problem"), klein = true, farbe = Farbe.gefahr) }
            Schalter("Einmal ansehen", a.einmal, "auswahl-einmal") { an -> modell.auswahl = modell.auswahl?.copy(einmal = an) }
            if (a.einmal) EinmalSendeHinweis()
            OutlinedTextField(
                modell.entwurf, { modell.entwurf = it },
                Modifier.fillMaxWidth().testTag("auswahl-text"),
                placeholder = { Text("Bildunterschrift (optional)", color = Farbe.leise) },
                textStyle = Schrift.text.copy(color = Farbe.text), maxLines = 4,
            )
            Knopf(
                if (modell.sendet) "Wird gesendet …" else "Senden", Modifier.testTag("auswahl-senden"),
                aktiv = a.sendbar && !modell.sendet, laeuft = modell.sendet,
            ) { bereich.launch { modell.auswahlSenden() } }
            Fehlerzeile(modell.fehler)
        }
    }
}

/** One square thumbnail with a remove button. */
@Composable
private fun Vorschaukachel(anhang: Auswahlanhang, modifier: Modifier, entfernen: () -> Unit) {
    val bild by produceState<Bitmap?>(null, anhang.id) {
        value = if (anhang.istBild) withContext(Dispatchers.Default) { Vorschaubild.dekodieren(anhang.inhalt, 480) } else null
    }
    val beschreibung = if (anhang.istBild) "Bild, ${Texte.groesse(anhang.groesse)}" else "${anhang.name}, ${Texte.groesse(anhang.groesse)}"
    Box(modifier.height(104.dp).clip(RoundedCornerShape(Tokens.RADIUS.dp)).background(Farbe.flaeche).border(1.dp, Farbe.rand, RoundedCornerShape(Tokens.RADIUS.dp)).testTag("auswahl-kachel")) {
        val b = bild
        if (b != null) {
            Image(
                b.asImageBitmap(), null, Modifier.fillMaxSize().semantics { contentDescription = beschreibung },
                contentScale = ContentScale.Crop,
            )
        } else {
            Column(
                Modifier.fillMaxSize().padding(6.dp).semantics(mergeDescendants = true) { contentDescription = beschreibung },
                verticalArrangement = Arrangement.Center, horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Icon(Icons.Outlined.Description, null, tint = Farbe.leise)
                Text(anhang.name, style = Schrift.info, color = Farbe.leise, maxLines = 2, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center)
            }
        }
        IconButton(entfernen, Modifier.align(Alignment.TopEnd).size(Tokens.TIPPFLAECHE.dp).testTag("auswahl-entfernen")) {
            Icon(
                Icons.Filled.Close, "Entfernen",
                Modifier.size(24.dp).background(Color.Black.copy(alpha = 0.6f), RoundedCornerShape(12.dp)).padding(3.dp),
                tint = Color.White,
            )
        }
    }
}
