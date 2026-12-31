package de.marlonmagdich.chat

import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.LocalActivityResultRegistryOwner
import androidx.activity.result.ActivityResultRegistry
import androidx.activity.result.ActivityResultRegistryOwner
import androidx.activity.result.contract.ActivityResultContract
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.core.app.ActivityOptionsCompat
import de.marlonmagdich.chat.ansichten.KontaktCodeAnsicht
import de.marlonmagdich.chat.ansichten.KontaktQrAnsicht
import de.marlonmagdich.chat.ansichten.LokaleNavigation
import de.marlonmagdich.chat.ansichten.Navigation
import de.marlonmagdich.chat.ansichten.Ziel
import de.marlonmagdich.chat.dienste.LokalerFotoleser
import de.marlonmagdich.chat.logik.KontaktHinzufuegen
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import uniffi.klient.Klient
import uniffi.klient.KontaktAnsicht
import uniffi.klient.Kontaktzustand
import uniffi.klient.NoHandle
import uniffi.klient.Weg

private class ScanKlient : Klient(NoHandle) {
    val codes = mutableListOf<String>()
    val qrs = mutableListOf<Pair<String, Boolean>>()

    private fun kontakt(z: Kontaktzustand, w: Weg) = KontaktAnsicht("lena", "g", z, w, 0uL, false, 1u, false)
    override suspend fun eigenerKontaktQr() = "eigener-qr-".repeat(20)
    override suspend fun kontaktcodeErstellen() = "eigener-code"
    override suspend fun kontaktcodeEinloesen(code: String): KontaktAnsicht {
        codes += code
        return kontakt(Kontaktzustand.UNVERIFIZIERT, Weg.CODE)
    }
    override suspend fun kontaktQrScannen(text: String, ausFoto: Boolean): KontaktAnsicht {
        qrs += text to ausFoto
        return kontakt(if (ausFoto) Kontaktzustand.UNVERIFIZIERT else Kontaktzustand.VERIFIZIERT, Weg.QR)
    }
}

/** Scanning invitations and personal QR codes (FE-16), without a server. */
class KontaktScanBildschirme(geraet: String, qualifier: String, dunkel: Boolean) : BildschirmTest(geraet, qualifier, dunkel) {
    private val k = ScanKlient()
    private val nav = Navigation(listOf(mutableStateListOf<Ziel>(Ziel.KontaktQr)), {}, { 0 })
    private val seite = "https://chat.marlonmagdich.de/einladung"
    /** Expires at hour 499584 (2026-12-28). */
    private val code = "003s-z000-0000-0000-0000-0000-0000-0000"
    private val ablauf = 499_584L * 3_600_000

    @Before
    fun kamera() {
        shadowOf(RuntimeEnvironment.getApplication().packageManager).setSystemFeature(PackageManager.FEATURE_CAMERA_ANY, true)
    }

    /** Answers every permission request and picker at once with [ergebnis]. */
    private fun antwort(ergebnis: Any) = object : ActivityResultRegistryOwner {
        override val activityResultRegistry = object : ActivityResultRegistry() {
            override fun <I, O> onLaunch(requestCode: Int, contract: ActivityResultContract<I, O>, input: I, options: ActivityOptionsCompat?) {
                @Suppress("UNCHECKED_CAST")
                dispatchResult(requestCode, ergebnis as O)
            }
        }
    }

    /** Text the scanner reads from the next chosen photo. */
    private var foto = ""
    private val gueltig = "zzzz-zzzz-zzzz-zzzz-zzzz-zzzz-zzzz-zzzz"

    private fun mitFoto(ansicht: @Composable () -> Unit) = bild(null) {
        CompositionLocalProvider(
            LocalActivityResultRegistryOwner provides antwort(Uri.parse("content://foto")),
            LokalerFotoleser provides { _, _ -> foto },
            LokaleNavigation provides nav,
        ) { ansicht() }
    }

    /** Scans [text] through the button of the screen; its feedback must contain [erwartet]. */
    private fun scannen(text: String, erwartet: String) {
        foto = text
        regel.onNodeWithTag("qr-foto").performScrollTo().performClick()
        regel.waitForIdle()
        regel.onNodeWithText(erwartet, substring = true).performScrollTo().assertIsDisplayed()
    }

    @Test
    fun beideCodesAufDerPersoenlichenSeite() {
        mitFoto { KontaktQrAnsicht(app, k) }
        scannen("$seite#kontakt=$gueltig", "Eine Einladung verifiziert nicht")
        assertEquals(listOf(gueltig), k.codes)
        scannen("persoenlich", "nicht verifiziert: Ein Foto")
        assertEquals(listOf("persoenlich" to true), k.qrs)
    }

    /** Each scan follows creating a code: the result used to stay hidden then (FE-16/R). */
    @Test
    fun beideCodesNachDemErstellenEinerEinladung() {
        mitFoto { KontaktCodeAnsicht(app, k) }
        fun erstellen() {
            regel.onNodeWithTag("code-erstellen").performScrollTo().performClick()
            regel.waitForIdle()
            regel.onNodeWithTag("eigener-kontaktcode").assertExists()
            regel.onNodeWithTag("meldung").assertDoesNotExist()
        }
        erstellen()
        scannen("$seite#kontakt=$gueltig", "Eine Einladung verifiziert nicht")
        assertEquals(listOf(gueltig), k.codes)
        erstellen()
        scannen("persoenlich", "nicht verifiziert: Ein Foto")
        assertEquals(listOf("persoenlich" to true), k.qrs)
        erstellen()
        scannen("$seite#einladung=$gueltig", "neues Konto")
        val fehler = regel.onNodeWithText("neues Konto", substring = true).fetchSemanticsNode().positionInRoot.y
        assertTrue("error in the upper card", fehler < regel.onNodeWithTag("eigener-kontaktcode").fetchSemanticsNode().positionInRoot.y)
        assertEquals(1, k.codes.size)
    }

    @Test
    fun einladungWirdEingeloestUndVerifiziertNicht() = runBlocking {
        val m = KontaktHinzufuegen(k)
        assertTrue(m.gescannt("$seite#kontakt=$code", ausFoto = false, jetztMs = ablauf - 1))
        assertEquals(listOf(code), k.codes)
        assertTrue(k.qrs.isEmpty())
        assertTrue(m.meldung!!.contains("verifiziert nicht"))
    }

    @Test
    fun abgelaufenUndNeuesKontoLoesenNichtsEin() = runBlocking {
        val m = KontaktHinzufuegen(k)
        assertFalse(m.gescannt("$seite#kontakt=$code", ausFoto = false, jetztMs = ablauf))
        assertTrue(m.fehler!!.contains("abgelaufen"))
        assertFalse(m.gescannt("$seite#einladung=$code", ausFoto = true, jetztMs = ablauf - 1))
        assertTrue(m.fehler!!.contains("neues Konto"))
        assertTrue(k.codes.isEmpty() && k.qrs.isEmpty())
    }

    @Test
    fun persoenlicherQrBehaeltDieQuelle() = runBlocking {
        val m = KontaktHinzufuegen(k)
        assertTrue(m.gescannt("persoenlich", ausFoto = false))
        assertTrue(m.meldung!!.contains("verifizierter Kontakt"))
        assertTrue(m.gescannt("persoenlich", ausFoto = true))
        assertTrue(m.meldung!!.contains("nicht verifiziert"))
        assertEquals(listOf("persoenlich" to false, "persoenlich" to true), k.qrs)
        assertTrue(k.codes.isEmpty())
    }

    @Test
    fun scannerOhneScrollenPersoenlich() {
        bild("scan-persoenlich") { CompositionLocalProvider(LokaleNavigation provides nav) { KontaktQrAnsicht(app, k) } }
        regel.onNodeWithTag("qr-scannen").assertIsDisplayed()
        regel.onNodeWithTag("qr-foto").assertIsDisplayed()
    }

    @Test
    fun scannerBeimEinladungscodeUndWegInDieEinstellungen() {
        bild(null) {
            CompositionLocalProvider(LocalActivityResultRegistryOwner provides antwort(false), LokaleNavigation provides nav) { KontaktCodeAnsicht(app, k) }
        }
        regel.onNodeWithTag("qr-scannen").assertIsDisplayed()
        regel.onNodeWithTag("qr-foto").assertIsDisplayed()
        regel.onNodeWithTag("kamera-einstellungen").assertDoesNotExist()
        speichern("scan-code")
        regel.onNodeWithTag("qr-scannen").performClick()
        regel.waitForIdle()
        speichern("scan-abgelehnt")
        regel.onNodeWithTag("kamera-einstellungen").performScrollTo().performClick()
        val i = shadowOf(RuntimeEnvironment.getApplication()).nextStartedActivity
        assertEquals(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, i.action)
        assertEquals("package:${RuntimeEnvironment.getApplication().packageName}", i.dataString)
    }
}
