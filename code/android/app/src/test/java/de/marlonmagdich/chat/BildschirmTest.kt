package de.marlonmagdich.chat

import android.graphics.Bitmap
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.captureToImage
import de.marlonmagdich.chat.gestaltung.SichererChatThema
import de.marlonmagdich.chat.logik.AppModell
import org.junit.After
import org.junit.Before
import org.junit.Rule
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File
import java.nio.file.Files

/**
 * Renders screens with the real host core (no Tor, loopback server address) on a small phone
 * (360×800 dp) and a large phone (412×915 dp), dark and light, as PNG files under
 * `app/build/bildschirme/` for the visual check (bild-pruefer). Subclasses add the screens.
 */
@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = android.app.Application::class)
abstract class BildschirmTest(private val geraet: String, private val qualifier: String, private val dunkel: Boolean) {
    @get:Rule val regel = createComposeRule()

    lateinit var verzeichnis: File
    lateinit var app: AppModell

    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun geraete(): List<Array<Any>> = listOf(
            arrayOf("klein", "w360dp-h800dp-xhdpi", true),
            arrayOf("gross", "w412dp-h915dp-xxhdpi", true),
            arrayOf("klein-hell", "w360dp-h800dp-xhdpi", false),
        )
    }

    @Before
    fun vorbereiten() {
        RuntimeEnvironment.setQualifiers(qualifier)
        verzeichnis = Files.createTempDirectory("chat-test").toFile()
        app = AppModell(AppModell.Konfiguration(server = "http://127.0.0.1:9", onion = null, verzeichnis = verzeichnis))
        app.starten()
    }

    @After
    fun aufraeumen() {
        // No close(): the compose rule disposes the screens (e.g. Koppeln.abbrechen) after @After.
        verzeichnis.deleteRecursively()
    }

    /** Local test server (build/testumgebung.sh), if `CHAT_UMGEBUNG` points at its folder. */
    val umgebung: Map<String, String>? by lazy {
        val ordner = System.getenv("CHAT_UMGEBUNG") ?: return@lazy null
        File(ordner, "umgebung").readLines().filter { "=" in it }.associate { it.substringBefore("=") to it.substringAfter("=").trim('"') }
    }

    /** Fresh invite from the running test server (operator CLI on its data folder). */
    fun neueEinladung(): String {
        val ordner = System.getenv("CHAT_UMGEBUNG")!!
        val p = ProcessBuilder(File(System.getProperty("jna.library.path"), "server").path, "einladung")
            .apply { environment()["CHAT_DATEN"] = "$ordner/daten" }
            .redirectErrorStream(true).start()
        val aus = p.inputStream.bufferedReader().readText()
        check(p.waitFor() == 0) { aus }
        return aus.trim().lines().last().split(" ").last()
    }

    /**
     * A registered account on the test server (skips the test without one). The app model is
     * re-created against the server; returns the passphrase.
     */
    fun konto(name: String = "t" + java.util.UUID.randomUUID().toString().take(8)): String {
        val u = umgebung
        org.junit.Assume.assumeTrue("CHAT_UMGEBUNG fehlt", u != null)
        verzeichnis.deleteRecursively()
        verzeichnis.mkdirs()
        app = AppModell(AppModell.Konfiguration(server = u!!.getValue("CHAT_SERVER"), onion = null, verzeichnis = verzeichnis))
        app.starten()
        val k = app.klient!!
        val v = uniffi.klient.passphraseErzeugen()
        kotlinx.coroutines.runBlocking { k.registrieren(name, neueEinladung(), v.text) }
        return v.text
    }

    /** Renders [inhalt] and stores `<name>-<geraet>.png`. */
    fun bild(name: String, inhalt: @Composable () -> Unit) {
        regel.setContent { SichererChatThema(dunkel = dunkel) { inhalt() } }
        regel.waitForIdle()
        speichern(name)
    }

    /** Stores the current screen. */
    fun speichern(name: String) {
        regel.waitForIdle()
        val ziel = File(System.getProperty("bildschirme") ?: "build/bildschirme").apply { mkdirs() }
        val b = regel.onRoot().captureToImage().asAndroidBitmap()
        File(ziel, "$name-$geraet.png").outputStream().use { b.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }
}
