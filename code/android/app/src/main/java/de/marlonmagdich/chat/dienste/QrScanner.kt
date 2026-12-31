package de.marlonmagdich.chat.dienste

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import com.google.mlkit.vision.barcode.BarcodeScannerOptions
import com.google.mlkit.vision.barcode.BarcodeScanning
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.common.InputImage
import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import de.marlonmagdich.chat.gestaltung.Fehlerzeile
import de.marlonmagdich.chat.gestaltung.Knopf
import de.marlonmagdich.chat.gestaltung.Knopfart
import de.marlonmagdich.chat.gestaltung.Tokens
import de.marlonmagdich.chat.gestaltung.formFeld
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.coroutines.resume

/** Where a QR text came from: only a live camera scan proves you face each other. */
enum class QrQuelle { KAMERA, FOTO }

private val qrOptionen = BarcodeScannerOptions.Builder().setBarcodeFormats(Barcode.FORMAT_QR_CODE).build()

/** QR codes in images (ML Kit, bundled model: no Google service needed). */
object QrBild {
    suspend fun lesen(c: Context, uri: Uri): String? {
        val bild = try {
            InputImage.fromFilePath(c, uri)
        } catch (_: Exception) {
            return null
        }
        val scanner = BarcodeScanning.getClient(qrOptionen)
        return suspendCancellableCoroutine { k ->
            scanner.process(bild)
                .addOnSuccessListener { l -> k.resume(l.firstNotNullOfOrNull { it.rawValue }) }
                .addOnFailureListener { k.resume(null) }
                .addOnCompleteListener { scanner.close() }
        }
    }

    /** QR code as bitmap (black on white, 4-module quiet zone). */
    fun erzeugen(text: String, groesse: Int = 512): Bitmap {
        val m = QRCodeWriter().encode(
            text, BarcodeFormat.QR_CODE, groesse, groesse,
            mapOf(EncodeHintType.MARGIN to 4, EncodeHintType.ERROR_CORRECTION to ErrorCorrectionLevel.M),
        )
        val pixel = IntArray(m.width * m.height) { i -> if (m[i % m.width, i / m.width]) 0xFF000000.toInt() else 0xFFFFFFFF.toInt() }
        return Bitmap.createBitmap(pixel, m.width, m.height, Bitmap.Config.ARGB_8888)
    }
}

/** Reads the QR code of a chosen photo; replaced in screen tests (ML Kit needs a device). */
val LokalerFotoleser = staticCompositionLocalOf<suspend (Context, Uri) -> String?> { QrBild::lesen }

/** QR code image with a description for screen readers. */
@Composable
fun QrCodeBild(text: String, beschriftung: String, modifier: Modifier = Modifier) {
    val bild = remember(text) { QrBild.erzeugen(text).asImageBitmap() }
    Image(
        bild,
        contentDescription = beschriftung,
        filterQuality = FilterQuality.None,
        modifier = modifier.widthIn(max = 260.dp).fillMaxWidth().aspectRatio(1f).background(Color.White).testTag("qr"),
    )
}

/**
 * QR input from the rear camera or a chosen photo (port of the iOS QrScanner).
 * `gelesen` returns true to stop the camera.
 */
@Composable
fun QrScanner(gelesen: suspend (String, QrQuelle) -> Boolean) {
    val c = LocalContext.current
    val fotoLesen = LokalerFotoleser.current
    val bereich = rememberCoroutineScope()
    var laeuft by remember { mutableStateOf(false) }
    var fehler by remember { mutableStateOf<String?>(null) }
    /** Camera permission denied: offer the way into the system settings. */
    var gesperrt by remember { mutableStateOf(false) }
    val kameraDa = remember { c.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY) }
    val erlaubnis = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
        gesperrt = !ok
        if (ok) laeuft = true else fehler = "Ohne Kamerazugriff kannst du ein Foto des QR-Codes wählen. Den Zugriff kannst du in den Android-Einstellungen erlauben."
    }
    val foto = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        bereich.launch {
            fehler = null
            val text = fotoLesen(c, uri)
            if (text == null) fehler = "Auf dem Bild wurde kein QR-Code erkannt." else gelesen(text, QrQuelle.FOTO)
        }
    }
    Column(verticalArrangement = Arrangement.spacedBy(Tokens.Abstand.S.dp)) {
        if (laeuft) {
            KameraVorschau(
                gefunden = { text -> bereich.launch { if (gelesen(text, QrQuelle.KAMERA)) laeuft = false } },
                fehlgeschlagen = {
                    laeuft = false
                    fehler = "Die Kamera ließ sich nicht öffnen. Du kannst stattdessen ein Foto des QR-Codes wählen."
                },
                modifier = Modifier.fillMaxWidth().aspectRatio(1f).clip(formFeld).semantics { contentDescription = "Kamerabild" },
            )
        }
        if (kameraDa) {
            Knopf(if (laeuft) "Kamera stoppen" else "QR-Code scannen", Modifier.testTag("qr-scannen"), Knopfart.ZWEIT) {
                fehler = null
                gesperrt = false
                when {
                    laeuft -> laeuft = false
                    ContextCompat.checkSelfPermission(c, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED -> laeuft = true
                    else -> erlaubnis.launch(Manifest.permission.CAMERA)
                }
            }
        }
        Knopf("QR-Code aus Foto lesen", Modifier.testTag("qr-foto"), Knopfart.ZWEIT) {
            foto.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
        }
        Fehlerzeile(fehler)
        if (gesperrt) {
            Knopf("Android-Einstellungen öffnen", Modifier.testTag("kamera-einstellungen"), Knopfart.ZWEIT) {
                try {
                    c.startActivity(
                        Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", c.packageName, null))
                            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                    )
                } catch (_: Exception) {
                    // No settings screen on this device: nothing to open.
                }
            }
        }
    }
}

/** Live rear-camera preview (CameraX) that reports QR codes. */
@Composable
private fun KameraVorschau(gefunden: (String) -> Unit, fehlgeschlagen: () -> Unit, modifier: Modifier) {
    val c = LocalContext.current
    val besitzer = LocalLifecycleOwner.current
    val vorschau = remember { PreviewView(c).apply { scaleType = PreviewView.ScaleType.FILL_CENTER } }
    DisposableEffect(besitzer) {
        val ausfuehrer = Executors.newSingleThreadExecutor()
        val scanner = BarcodeScanning.getClient(qrOptionen)
        val gemeldet = AtomicBoolean(false)
        val zukunft = ProcessCameraProvider.getInstance(c)
        var anbieter: ProcessCameraProvider? = null
        zukunft.addListener({
            try {
                val p = zukunft.get()
                anbieter = p
                val bild = Preview.Builder().build().also { it.surfaceProvider = vorschau.surfaceProvider }
                val analyse = ImageAnalysis.Builder().setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST).build()
                analyse.setAnalyzer(ausfuehrer) { proxy ->
                    val medien = proxy.image
                    if (medien == null || gemeldet.get()) {
                        proxy.close()
                        return@setAnalyzer
                    }
                    scanner.process(InputImage.fromMediaImage(medien, proxy.imageInfo.rotationDegrees))
                        .addOnSuccessListener { l ->
                            val t = l.firstNotNullOfOrNull { it.rawValue }
                            if (t != null && gemeldet.compareAndSet(false, true)) {
                                gefunden(t)
                                // Allow the next code after a short pause (wrong code → keep scanning).
                                vorschau.postDelayed({ gemeldet.set(false) }, 1500)
                            }
                        }
                        .addOnCompleteListener { proxy.close() }
                }
                p.unbindAll()
                p.bindToLifecycle(besitzer, CameraSelector.DEFAULT_BACK_CAMERA, bild, analyse)
            } catch (_: Exception) {
                fehlgeschlagen()
            }
        }, ContextCompat.getMainExecutor(c))
        onDispose {
            anbieter?.unbindAll()
            scanner.close()
            ausfuehrer.shutdown()
        }
    }
    AndroidView({ vorschau }, modifier.padding(0.dp))
}
