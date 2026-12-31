package de.marlonmagdich.chat

import android.graphics.Bitmap
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.isDialog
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

    /**
     * Demo mode for the store screenshots (BA-25 T08, `CHAT_VORFUEHRUNG=1`): natural names and
     * texts, only the large dark device (build/android_eintragsbilder.sh).
     */
    val vorfuehrung: Boolean = System.getenv("CHAT_VORFUEHRUNG") == "1"

    fun nurVorfuehrungsgeraet() {
        if (vorfuehrung) org.junit.Assume.assumeTrue("Vorführung nur gross/dunkel", geraet == "gross" && dunkel)
    }
    lateinit var app: AppModell

    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun geraete(): List<Array<Any>> = listOf(
            arrayOf("klein", "w360dp-h800dp-xhdpi", true),
            arrayOf("gross", "w412dp-h915dp-xxhdpi", true),
            arrayOf("klein-hell", "w360dp-h800dp-xhdpi", false),
        )

        private const val KONTO_ORDNER = "chat.test.konto.ordner"
        private const val KONTO_PASSPHRASE = "chat.test.konto.passphrase"
        private const val KONTO_KLIENT = "chat.test.konto.klient"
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
        val ordner = System.getenv("CHAT_UMGEBUNG")?.takeIf { it.isNotEmpty() } ?: return@lazy null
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
     * A registered account on the test server (skips the test without one); returns the
     * passphrase. The server allows only 10 registrations per hour and IP, so all tests of one
     * JVM share one account: the first call registers it ([name] applies only then), later calls
     * close the previous test's core and re-open and unlock the same store.
     */
    fun konto(name: String = "t" + java.util.UUID.randomUUID().toString().take(8)): String {
        val u = umgebung
        org.junit.Assume.assumeTrue("CHAT_UMGEBUNG fehlt", u != null)
        val p = System.getProperties()
        // Stored as AutoCloseable: the property map is JVM-wide, independent of the sandbox class loader.
        (p[KONTO_KLIENT] as? AutoCloseable)?.close()
        val ordner = p.getProperty(KONTO_ORDNER)?.let(::File) ?: Files.createTempDirectory("chat-konto").toFile().also { o ->
            Runtime.getRuntime().addShutdownHook(Thread { o.deleteRecursively() })
        }
        app = AppModell(AppModell.Konfiguration(server = u!!.getValue("CHAT_SERVER"), onion = null, verzeichnis = ordner))
        app.starten()
        val k = app.klient!!
        val passphrase = p.getProperty(KONTO_PASSPHRASE)
        if (passphrase == null) {
            val v = uniffi.klient.passphraseErzeugen()
            kotlinx.coroutines.runBlocking { k.registrieren(name, neueEinladung(), v.text) }
            p.setProperty(KONTO_ORDNER, ordner.path)
            p.setProperty(KONTO_PASSPHRASE, v.text)
        } else {
            kotlinx.coroutines.runBlocking { k.entsperrenMitPassphrase(passphrase) }
        }
        p[KONTO_KLIENT] = k
        return p.getProperty(KONTO_PASSPHRASE)
    }

    /** Renders [inhalt] and stores `<name>-<geraet>.png` (nothing stored for `name = null`). */
    fun bild(name: String?, inhalt: @Composable () -> Unit) {
        regel.setContent { SichererChatThema(dunkel = dunkel) { inhalt() } }
        regel.waitForIdle()
        if (name != null) speichern(name)
    }

    /** Stores the current screen, or only the open dialog (a window of its own). */
    fun speichern(name: String, dialog: Boolean = false) {
        regel.waitForIdle()
        val ziel = File(System.getProperty("bildschirme") ?: "build/bildschirme").apply { mkdirs() }
        val b = (if (dialog) regel.onNode(isDialog()) else regel.onRoot()).captureToImage().asAndroidBitmap()
        File(ziel, "$name-$geraet.png").outputStream().use { b.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }
}
