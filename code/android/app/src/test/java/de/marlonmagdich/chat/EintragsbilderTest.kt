package de.marlonmagdich.chat

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Typeface
import android.graphics.drawable.AdaptiveIconDrawable
import androidx.core.content.ContextCompat
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File

/**
 * Google Play listing graphics (BA-25 T08): app icon 512×512 and feature graphic 1024×500 from the
 * launcher icon and the colour tokens. Runs only with CHAT_EINTRAGSBILDER=1
 * (build/android_eintragsbilder.sh), because it writes into fastlane/metadata.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = android.app.Application::class)
class EintragsbilderTest {
    private val ziel = File(System.getenv("CHAT_EINTRAGSBILDER_ZIEL") ?: "../fastlane/metadata/android/de-DE/images")

    private fun symbol(groesse: Int): Bitmap {
        val c = RuntimeEnvironment.getApplication()
        val d = ContextCompat.getDrawable(c, R.mipmap.ic_launcher) as AdaptiveIconDrawable
        val b = Bitmap.createBitmap(groesse, groesse, Bitmap.Config.ARGB_8888)
        val leinwand = Canvas(b)
        // Full 108 dp canvas of both layers; Play applies its own mask.
        d.background?.apply { setBounds(0, 0, groesse, groesse); draw(leinwand) }
        d.foreground?.apply { setBounds(0, 0, groesse, groesse); draw(leinwand) }
        return b
    }

    private fun speichern(b: Bitmap, name: String) {
        ziel.mkdirs()
        File(ziel, name).outputStream().use { b.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    @Test
    fun eintragsbilder() {
        assumeTrue("CHAT_EINTRAGSBILDER fehlt", System.getenv("CHAT_EINTRAGSBILDER") == "1")
        speichern(symbol(512), "icon.png")

        val b = Bitmap.createBitmap(1024, 500, Bitmap.Config.ARGB_8888)
        val l = Canvas(b)
        l.drawColor(Color.rgb(0x0C, 0x0C, 0x0E))
        l.drawBitmap(symbol(300), 72f, 100f, Paint(Paint.FILTER_BITMAP_FLAG))
        val titel = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.rgb(0xF5, 0xF5, 0xF6)
            textSize = 76f
            typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
        }
        val zeile = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.rgb(0x9A, 0x9A, 0xA3)
            textSize = 34f
            typeface = Typeface.SANS_SERIF
        }
        l.drawText(RuntimeEnvironment.getApplication().getString(R.string.app_name), 420f, 225f, titel)
        l.drawText("Ende-zu-Ende und quantensicher", 424f, 290f, zeile)
        l.drawText("verschlüsselt. Ohne Telefonnummer.", 424f, 336f, zeile)
        // Play wants the feature graphic without alpha: copy onto an opaque bitmap.
        val ohneAlpha = b.copy(Bitmap.Config.RGB_565, false)
        speichern(ohneAlpha, "featureGraphic.png")

        // Phone screenshots from the dark „gross“ screen tests (app/build/bildschirme), padded to
        // at most 2:1 with the background colour (Play rejects longer images).
        val quelle = File(System.getenv("CHAT_BILDSCHIRME") ?: "build/bildschirme")
        val bildschirme = listOf("chatliste", "chat", "sicherheitsnummer", "kontakt-qr", "sicherheit", "einstellungen")
        val telefon = File(ziel, "phoneScreenshots").apply { deleteRecursively(); mkdirs() }
        bildschirme.forEachIndexed { i, name ->
            val datei = File(quelle, "$name-gross.png")
            check(datei.exists()) { "Bildschirm fehlt: $datei (erst die Bildschirmtests mit CHAT_UMGEBUNG laufen lassen)" }
            val bild = android.graphics.BitmapFactory.decodeFile(datei.path)
            val breite = maxOf(bild.width, (bild.height + 1) / 2)
            val hoehe = maxOf(bild.height, (bild.width + 1) / 2)
            val aus = Bitmap.createBitmap(breite, hoehe, Bitmap.Config.ARGB_8888)
            Canvas(aus).apply {
                drawColor(Color.rgb(0x0C, 0x0C, 0x0E))
                drawBitmap(bild, ((breite - bild.width) / 2).toFloat(), ((hoehe - bild.height) / 2).toFloat(), null)
            }
            File(telefon, "${i + 1}_$name.png").outputStream().use { aus.compress(Bitmap.CompressFormat.PNG, 100, it) }
        }
    }
}
