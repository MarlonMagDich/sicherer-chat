package de.marlonmagdich.chat

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import de.marlonmagdich.chat.ansichten.LokaleNavigation
import de.marlonmagdich.chat.ansichten.Navigation
import de.marlonmagdich.chat.ansichten.Ziel
import de.marlonmagdich.chat.ansichten.ZielAnsicht
import org.robolectric.RuntimeEnvironment
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import de.marlonmagdich.chat.ansichten.AnhangVorschau
import de.marlonmagdich.chat.ansichten.Hauptansicht
import de.marlonmagdich.chat.logik.Auswahlanhang
import de.marlonmagdich.chat.logik.ChatModell
import androidx.compose.ui.test.assertIsNotEnabled
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.klient.passphraseGeneriert
import java.io.File
import java.nio.file.Files
import java.util.UUID

/**
 * Unlocked app (BA-24/T06): chat list, chat with the scripted partner (reply and one-time
 * message), contacts, contact detail, safety number, adding contacts, new group and settings.
 *
 * The partner is a fresh `gegenstelle` process per run: its contact code is single-use, and the
 * test runs once per device size, so the shared `CHAT_KONTAKTCODE` of the test environment
 * would only work for the first run.
 */
class HauptBildschirme(geraet: String, qualifier: String, dunkel: Boolean) : BildschirmTest(geraet, qualifier, dunkel) {

    /** Starts a partner with a unique name; returns the process and its contact code. */
    private fun gegenstelle(): Pair<Process, String> {
        val ordner = Files.createTempDirectory("gegenstelle").toFile()
        val code = File(ordner, "kontaktcode")
        val log = File(ordner, "log")
        val programm = File(System.getProperty("jna.library.path"), "examples/gegenstelle")
        val p = ProcessBuilder(programm.path, umgebung!!.getValue("CHAT_SERVER"), neueEinladung(), code.path)
            .apply {
                environment()["GEGENSTELLE_NAME"] = if (vorfuehrung) "jonas" else "g" + UUID.randomUUID().toString().take(8)
                if (vorfuehrung) environment()["GEGENSTELLE_VORFUEHRUNG"] = "1" else environment()["GEGENSTELLE_OHNE_SCHUTZ"] = "1"
                redirectErrorStream(true)
                redirectOutput(log)
            }
            .start()
        val bis = System.currentTimeMillis() + 60_000
        while (code.length() == 0L) {
            check(p.isAlive) { "gegenstelle beendet: " + log.readText() }
            check(System.currentTimeMillis() < bis) { "gegenstelle: kein Kontaktcode" }
            Thread.sleep(200)
        }
        Thread.sleep(200)
        return p to code.readText().trim()
    }

    /** Lets running animations (tab indicator, ripples) finish before a capture. */
    private fun bildRuhig(name: String) {
        regel.mainClock.advanceTimeBy(1_000)
        speichern(name)
    }

    private fun da(tag: String) = regel.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().isNotEmpty()
    private fun textDa(text: String) = regel.onAllNodes(hasText(text, substring = true)).fetchSemanticsNodes().isNotEmpty()

    private fun klick(tag: String) {
        regel.onNodeWithTag(tag).performScrollTo().performClick()
        regel.waitForIdle()
    }

    private fun klickOhneScroll(tag: String) {
        regel.onNodeWithTag(tag).performClick()
        regel.waitForIdle()
    }

    private fun angezeigtePassphrase(): String =
        regel.onNodeWithTag("passphrase").fetchSemanticsNode().config[SemanticsProperties.ContentDescription].first()

    /**
     * AE-19: the emergency passphrase is only generated: regenerate, answer the recall questions
     * from the shown words, save.
     */
    private fun notfallEinrichten(passphrase: String) {
        regel.onNodeWithTag("notfall-passphrase").performScrollTo().performTextInput(passphrase)
        val vorher = angezeigtePassphrase()
        klick("passphrase-erzeugen")
        val text = angezeigtePassphrase()
        assertNotEquals(vorher, text)
        assertTrue(text, passphraseGeneriert(text))
        val zahl = text.split(" ").first { it.length == 2 && it.all(Char::isDigit) }
        val woerter = text.split(" ").toMutableList().also { it.remove(zahl) }
        klick("passphrase-weiter")
        // Wrong answers first: back to the words, nothing saved.
        regel.onNodeWithTag("passphrase-abfrage-zahl").performScrollTo().performTextInput("0")
        woerter.indices.filter { da("passphrase-abfrage-$it") }.forEach {
            regel.onNodeWithTag("passphrase-abfrage-$it").performScrollTo().performTextInput("falsch")
        }
        klick("notfall-speichern")
        regel.waitUntil(5_000) { da("passphrase-weiter") }
        assertEquals(text, angezeigtePassphrase())
        klick("passphrase-weiter")
        val fragen = woerter.indices.filter { da("passphrase-abfrage-$it") }
        assertEquals(2, fragen.size)
        regel.onNodeWithTag("passphrase-abfrage-zahl").performScrollTo().performTextInput(zahl)
        fragen.forEach { regel.onNodeWithTag("passphrase-abfrage-$it").performScrollTo().performTextInput(woerter[it]) }
        klick("notfall-speichern")
        regel.waitUntil(30_000) { textDa("Die Notfall-Passphrase ist eingerichtet.") }
        assertTrue(app.klient!!.notfallEingerichtet())
    }

    private val geraetName = geraet

    /**
     * BA-30 „Stummschalten“ in the contact info and the group info on a 390×844 dp phone: the
     * switch syncs through the core, the state survives a reload, the chat list shows the icon.
     */
    @Test
    fun stummschalten() {
        org.junit.Assume.assumeTrue(!vorfuehrung && (geraetName == "klein" || geraetName == "klein-hell"))
        RuntimeEnvironment.setQualifiers("w390dp-h844dp-xxhdpi")
        konto()
        val k = app.klient!!
        val (partner, code) = gegenstelle()
        try {
            val kontakt = runBlocking { k.kontaktcodeEinloesen(code) }
            val gruppe = runBlocking { k.gruppeAnlegen("Grillabend", listOf(kontakt.gruppe)) }.gruppe
            val stapel = mutableStateListOf<Ziel>(Ziel.Kontakt(kontakt.gruppe))
            bild(null) {
                val nav = Navigation(listOf(stapel), {}, { 0 })
                CompositionLocalProvider(LokaleNavigation provides nav) { ZielAnsicht(app, k, stapel.last()) }
            }
            regel.waitUntil(30_000) { da("stummschalten") }
            regel.onNodeWithTag("stummschalten").performScrollTo().assertIsOff().performClick()
            regel.waitUntil(30_000) { regel.onNodeWithTag("stummschalten").fetchSemanticsNode().config[SemanticsProperties.ToggleableState] == ToggleableState.On }
            assertTrue(kontakt.gruppe in runBlocking { k.stummeChats() })
            bildRuhig("kontakt-stumm-390x844")

            stapel.add(Ziel.Gruppe(gruppe))
            regel.waitUntil(30_000) { da("stummschalten") && da("gruppe-info") }
            regel.onNodeWithTag("stummschalten").performScrollTo().assertIsOff().performClick()
            regel.waitUntil(30_000) { gruppe in runBlocking { k.stummeChats() } }
            regel.onNodeWithTag("stummschalten").assertIsOn()
            bildRuhig("gruppe-stumm-390x844")

            stapel.clear()
            stapel.add(Ziel.Kontakt(kontakt.gruppe))
            regel.waitUntil(30_000) { da("stummschalten") }
            regel.waitUntil(10_000) { regel.onNodeWithTag("stummschalten").fetchSemanticsNode().config[SemanticsProperties.ToggleableState] == ToggleableState.On }
            regel.onNodeWithTag("stummschalten").performScrollTo().performClick()
            regel.waitUntil(30_000) { kontakt.gruppe !in runBlocking { k.stummeChats() } }
            assertTrue(gruppe in runBlocking { k.stummeChats() })
        } finally {
            partner.destroy()
        }
    }

    /** AE-21: preview before sending – total limit, remove single images, einmal toggle, send. */
    @Test
    fun anhangVorschau() {
        org.junit.Assume.assumeTrue(!vorfuehrung && (geraetName == "klein" || geraetName == "klein-hell"))
        RuntimeEnvironment.setQualifiers("w390dp-h844dp-xxhdpi")
        konto()
        val k = app.klient!!
        val (partner, code) = gegenstelle()
        try {
            val kontakt = runBlocking { k.kontaktcodeEinloesen(code) }
            val m = ChatModell(k, kontakt.gruppe)
            fun jpeg(farbe: Int) = java.io.ByteArrayOutputStream().also { o ->
                android.graphics.Bitmap.createBitmap(400, 300, android.graphics.Bitmap.Config.ARGB_8888)
                    .apply { eraseColor(farbe) }.compress(android.graphics.Bitmap.CompressFormat.JPEG, 85, o)
            }.toByteArray()
            val gross = { Auswahlanhang("gross.jpg", "image/jpeg", ByteArray(13 * 1024 * 1024) { 1 }, null) }
            m.vorschauOeffnen(
                listOf(
                    Auswahlanhang("bild.jpg", "image/jpeg", jpeg(0xFF3366CC.toInt()), null),
                    Auswahlanhang("bild.jpg", "image/jpeg", jpeg(0xFF33AA66.toInt()), null),
                    gross(), gross(),
                ),
            )
            bild(null) { AnhangVorschau(m) }
            regel.waitUntil(10_000) { da("auswahl-problem") }
            assertTrue(textDa("Die Auswahl ist zusammen zu groß"))
            regel.onNodeWithTag("auswahl-senden").assertIsNotEnabled()
            bildRuhig("anhang-vorschau-zu-gross-390x844")

            // Remove the two large items in the preview: now sendable.
            repeat(2) {
                regel.onAllNodes(hasTestTag("auswahl-entfernen"))[2].performClick()
                regel.waitForIdle()
            }
            assertTrue(!da("auswahl-problem"))
            assertTrue(textDa("2 Bilder"))
            klick("auswahl-einmal")
            assertEquals(true, m.auswahl?.einmal)
            bildRuhig("anhang-vorschau-390x844")

            klick("auswahl-senden")
            regel.waitUntil(60_000) { m.auswahl == null }
            val gesendet = runBlocking { k.nachrichten(kontakt.gruppe) }.filter { it.eigen && !it.system }
            assertEquals(2, gesendet.size)
            assertTrue(gesendet.all { it.einmal })
        } finally {
            partner.destroy()
        }
    }

    /** AE-21: voice message in the chat (player) and the recording bar with countdown. */
    @Test
    fun sprachnachricht() {
        org.junit.Assume.assumeTrue(!vorfuehrung && (geraetName == "klein" || geraetName == "klein-hell"))
        RuntimeEnvironment.setQualifiers("w390dp-h844dp-xxhdpi")
        konto()
        val k = app.klient!!
        val (partner, code) = gegenstelle()
        try {
            val kontakt = runBlocking { k.kontaktcodeEinloesen(code) }
            runBlocking { k.sprachnachrichtSenden(kontakt.gruppe, ByteArray(4000) { 1 }, "audio/mp4", 42u, false) }
            val stapel = mutableStateListOf<Ziel>(Ziel.Chat(kontakt.gruppe))
            bild(null) {
                val nav = Navigation(listOf(stapel), {}, { 0 })
                CompositionLocalProvider(LokaleNavigation provides nav) { ZielAnsicht(app, k, stapel.last()) }
            }
            regel.waitUntil(30_000) { da("sprache-abspielen") && da("aufnehmen") }
            assertTrue(textDa("0:42"))
            bildRuhig("sprachnachricht-390x844")

            org.robolectric.Shadows.shadowOf(RuntimeEnvironment.getApplication()).grantPermissions(android.Manifest.permission.RECORD_AUDIO)
            klickOhneScroll("aufnehmen")
            regel.waitUntil(10_000) { da("aufnahme") }
            assertTrue(textDa("· noch "))
            bildRuhig("aufnahme-390x844")
            klickOhneScroll("aufnahme-abbrechen")
            regel.waitUntil(10_000) { da("aufnehmen") }
            val ordner = java.io.File(RuntimeEnvironment.getApplication().cacheDir, "sprache")
            assertEquals(0, ordner.listFiles()?.size ?: 0)
        } finally {
            partner.destroy()
        }
    }

    @Test
    fun hauptansicht() {
        nurVorfuehrungsgeraet()
        val passphrase = if (vorfuehrung) konto("max") else konto()
        val k = app.klient!!
        val (partner, code) = gegenstelle()
        try {
            val kontakt = runBlocking { k.kontaktcodeEinloesen(code) }
            val gruppe = kontakt.gruppe
            var zuletzt = 0L
            /** Fetches the chat from the server at most every 2 s while waiting. */
            fun abholen() {
                val jetzt = System.currentTimeMillis()
                if (jetzt - zuletzt > 2000) {
                    zuletzt = jetzt
                    runBlocking { k.abholen(gruppe) }
                }
            }

            bild("chatliste-start") { Hauptansicht(app) }
            regel.waitUntil(30_000) { da("chat-${kontakt.name}") }

            // Chat: send „Hallo“, wait for the reply and the partner's one-time message.
            klickOhneScroll("chat-${kontakt.name}")
            regel.waitUntil(30_000) { da("eingabe") }
            regel.onNodeWithTag("eingabe").performTextInput(if (vorfuehrung) "Klar, bin dabei!" else "Hallo")
            klickOhneScroll("senden")
            regel.waitUntil(60_000) {
                abholen()
                textDa(if (vorfuehrung) "Super, dann bis Samstag!" else "Antwort: Hallo") && textDa("Einmal-Nachricht – antippen zum Öffnen") &&
                    regel.onAllNodes(hasContentDescription("Sprachnachricht aufnehmen")).fetchSemanticsNodes().isNotEmpty()
            }
            bildRuhig("chat")

            if (!vorfuehrung) {
                // AE-20: peer warning banner at the top, details behind „i“.
                regel.waitUntil(60_000) {
                    abholen()
                    da("warnung-bildschirmschutz")
                }
                assertTrue(textDa("Dein Kontakt hat keinen Screenshot-Schutz"))
                bildRuhig("chat-warnung")
                klickOhneScroll("warnung-info-bildschirmschutz")
                regel.waitUntil(5_000) { textDa("Bildschirmschutz aus") }
                regel.onNodeWithText("OK").performClick()

                // AE-20: delete an own message for everyone (long press, confirm).
                val vorher = regel.onAllNodes(hasText("Hallo")).fetchSemanticsNodes().size
                regel.onAllNodes(hasTestTag("blase-eigen")).onFirst().performTouchInput { longClick() }
                regel.waitUntil(5_000) { da("fuer-alle-loeschen") }
                klickOhneScroll("fuer-alle-loeschen")
                regel.waitUntil(5_000) { textDa("Nachricht für alle löschen?") }
                bildRuhig("loeschen-frage")
                klickOhneScroll("bestaetigen")
                regel.waitUntil(30_000) { regel.onAllNodes(hasText("Hallo")).fetchSemanticsNodes().size < vorher }
            }

            // One-time view.
            klickOhneScroll("einmal-oeffnen")
            regel.waitUntil(30_000) { da("einmal-text") }
            bildRuhig("einmal")
            klickOhneScroll("einmal-schliessen")
            regel.waitUntil(30_000) { da("eingabe") }

            // Self-destruct rule sheet.
            klickOhneScroll("regel")
            regel.waitUntil(10_000) { da("regel-speichern") }
            bildRuhig("regel")
            klickOhneScroll("regel-abbrechen")
            if (!vorfuehrung) {
                // AE-20: unsaved change → ask; „Speichern“ shows the confirmation, then closes.
                klickOhneScroll("regel")
                regel.waitUntil(10_000) { da("regel-speichern") }
                klick("regel-nach-ansehen")
                regel.onAllNodes(hasTestTag("regel-nach-ansehen-option")).onFirst().performClick()
                regel.waitForIdle()
                klickOhneScroll("regel-abbrechen")
                regel.waitUntil(5_000) { textDa("Ungespeicherte Änderungen") }
                bildRuhig("regel-ungespeichert")
                klickOhneScroll("nachfrage-speichern")
                regel.waitUntil(30_000) { da("regel-gespeichert") }
                regel.waitUntil(10_000) { da("eingabe") }
            }

            // Contact detail with device badge, safety number.
            klickOhneScroll("kontakt-info")
            regel.waitUntil(30_000) { da("geraetestufe") && da("chat-lesebestaetigungen") }
            bildRuhig("kontakt-detail")
            klick("sicherheitsnummer-oeffnen")
            regel.waitUntil(30_000) { da("sicherheitsnummer") }
            bildRuhig("sicherheitsnummer")
            klickOhneScroll("zurueck")
            klickOhneScroll("zurueck")
            klickOhneScroll("zurueck")
            regel.waitUntil(30_000) { da("chat-${kontakt.name}") }
            bildRuhig("chatliste")

            // Contacts and adding contacts.
            klickOhneScroll("reiter-kontakte")
            regel.waitUntil(30_000) { da("kontakt-${kontakt.name}") }
            bildRuhig("kontakte")
            klick("per-qr")
            regel.waitUntil(30_000) { da("qr") }
            bildRuhig("kontakt-qr")
            klickOhneScroll("zurueck")
            klick("per-name")
            bildRuhig("kontakt-name")
            klickOhneScroll("zurueck")
            klick("per-code")
            klick("code-erstellen")
            regel.waitUntil(30_000) { da("eigener-kontaktcode") }
            bildRuhig("kontakt-code")
            klickOhneScroll("zurueck")

            // FE-15: an opened invite link goes straight to the filled-in code and redeems nothing.
            klickOhneScroll("reiter-chats")
            val fremd = "zzzz-zzzz-zzzz-zzzz-zzzz-zzzz-zzzz-zzzz"
            regel.runOnUiThread { app.linkErhalten("https://chat.marlonmagdich.de/einladung#kontakt=$fremd") }
            regel.waitUntil(10_000) { da("kontakt-code") && textDa(fremd) }
            assertEquals(null, app.links.kontakt)
            klickOhneScroll("zurueck")

            // New group (back on the chats tab: first tap switches, second clears the stack).
            klickOhneScroll("reiter-chats")
            klickOhneScroll("reiter-chats")
            klickOhneScroll("neue-gruppe")
            regel.waitUntil(30_000) { da("wahl-${kontakt.name}") }
            regel.onNodeWithTag("gruppenname").performTextInput("Grillabend")
            klick("wahl-${kontakt.name}")
            bildRuhig("gruppe-neu")
            klickOhneScroll("zurueck")

            // Settings.
            klickOhneScroll("reiter-einstellungen")
            val eigenerName = runBlocking { k.benutzername() }
            regel.waitUntil(30_000) { textDa(eigenerName) }
            bildRuhig("einstellungen")
            klick("mehr-sicherheit")
            bildRuhig("sicherheit")
            klickOhneScroll("zurueck")
            klick("notfall-einstellen")
            regel.waitUntil(10_000) { da("passphrase-weiter") }
            bildRuhig("notfall")
            notfallEinrichten(passphrase)
            klickOhneScroll("zurueck")
            klick("geraete-verwalten")
            regel.waitUntil(30_000) { textDa("Dieses Gerät") }
            bildRuhig("geraete")
        } finally {
            partner.destroy()
        }
    }
}
