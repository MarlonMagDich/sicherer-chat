package de.marlonmagdich.chat

import android.os.Looper
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import de.marlonmagdich.chat.ansichten.ChatAnsicht
import de.marlonmagdich.chat.ansichten.LokaleNavigation
import de.marlonmagdich.chat.ansichten.Navigation
import de.marlonmagdich.chat.ansichten.Ziel
import de.marlonmagdich.chat.logik.AppModell
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.robolectric.Shadows.shadowOf
import uniffi.klient.Klient
import uniffi.klient.Mitgliedsstand
import java.io.File

/**
 * BA-41/T09 with real cores against `build/testumgebung.sh`: three accounts, a shared group, a contact
 * made from it, the typing bubble in the chat screen. One screen size: three registrations per run.
 */
class GruppenEndeZuEnde(private val groesse: String, qualifier: String, dunkel: Boolean) : BildschirmTest(groesse, qualifier, dunkel) {
    private class Konto(val name: String, val app: AppModell) {
        val k: Klient get() = app.klient!!
    }

    /** Runs core calls while the main thread goes on: the app's own core calls are driven from there. */
    private fun <T> lauf(wo: CoroutineDispatcher = Dispatchers.Default, arbeit: suspend () -> T): T {
        val d = CoroutineScope(wo).async { arbeit() }
        while (!d.isCompleted) {
            shadowOf(Looper.getMainLooper()).idle()
            Thread.sleep(5)
        }
        return runBlocking { d.await() }
    }

    private fun neuesKonto(anfang: String): Konto {
        val name = anfang + java.util.UUID.randomUUID().toString().take(6)
        val a = AppModell(AppModell.Konfiguration(server = umgebung!!.getValue("CHAT_SERVER"), onion = null, verzeichnis = File(verzeichnis, name)))
        a.starten()
        lauf { a.klient!!.registrieren(name, neueEinladung(), uniffi.klient.passphraseErzeugen().text) }
        lauf(Dispatchers.Main) { a.entsperrt() }
        return Konto(name, a)
    }

    private fun da(tag: String) = regel.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().isNotEmpty()
    private fun textDa(text: String) = regel.onAllNodes(hasText(text)).fetchSemanticsNodes().isNotEmpty()

    /** Fetches on every account until [bedingung] holds. */
    private fun bis(was: String, konten: List<Konto>, bedingung: suspend () -> Boolean) {
        val ende = System.nanoTime() + 40_000_000_000
        while (System.nanoTime() < ende) {
            val fertig = lauf {
                konten.forEach { it.k.eingangAbholen(); it.k.synchronisieren() }
                bedingung()
            }
            regel.waitForIdle()
            if (fertig) return
            Thread.sleep(200)
        }
        throw AssertionError("Zeit abgelaufen: $was")
    }

    @Test
    fun gruppeKontaktUndTippen() {
        assumeTrue("CHAT_UMGEBUNG fehlt", umgebung != null)
        assumeTrue("one screen size is enough", groesse == "klein")
        val a = neuesKonto("anna")
        val b = neuesKonto("ben")
        val c = neuesKonto("cara")
        val alle = listOf(a, b, c)
        for (x in listOf(b, c)) lauf { x.k.kontaktcodeEinloesen(a.k.kontaktcodeErstellen()) }
        bis("A has both contacts", listOf(a)) { a.k.kontakte().size == 2 }
        val chats = lauf { a.k.kontakte().associate { it.name to it.gruppe } }

        // A creates the group with B, then adds C: a line for all three.
        val g = lauf { a.k.gruppeAnlegen("Runde", listOf(chats.getValue(b.name))) }.gruppe
        bis("B is in the group", listOf(b)) { b.k.gruppen().any { it.gruppe == g } }
        lauf { a.k.gruppeMitgliederHinzufuegen(g, listOf(chats.getValue(c.name))) }
        suspend fun zeilen(x: Konto) = x.k.nachrichten(g).filter { it.system }.map { it.text }
        bis("everyone has the line", alle) { c.k.gruppen().any { it.gruppe == g } && alle.all { zeilen(it).isNotEmpty() } && zeilen(b).size == 2 }
        lauf {
            assertTrue("${zeilen(a)}", "Du hast ${c.name} hinzugefügt" in zeilen(a))
            assertTrue("${zeilen(b)}", "${a.name} hat ${c.name} hinzugefügt" in zeilen(b))
            assertEquals(listOf("${a.name} hat dich hinzugefügt"), zeilen(c))
            c.k.senden(g, "Hallo Runde", false)
        }

        // C sees nothing yet of B; C asks B from the group by tapping B's name in C's screen.
        lauf { b.k.senden(g, "Hallo cara", false) }
        bis("messages are there", alle) { c.k.nachrichten(g).any { it.text == "Hallo cara" } }
        val ziele = mutableStateListOf<Ziel>()
        val nav = Navigation(listOf(ziele), {}, { 0 })
        bild(null) { CompositionLocalProvider(LokaleNavigation provides nav) { ChatAnsicht(c.app, c.k, g) } }
        regel.waitUntil(20_000) { textDa("Hallo cara") && da("absender") }
        suspend fun stand(x: Konto, y: Konto) = x.k.gruppe(g).mitglieder.first { it.name == y.name }.stand
        assertEquals(Mitgliedsstand.Keiner, lauf { stand(c, b) })
        regel.onNodeWithTag("absender").performClick()
        regel.waitUntil(10_000) { da("mitglied-aktion") }
        regel.onNodeWithTag("mitglied-aktion").assertTextContains("Als Kontakt hinzufügen").performClick()
        regel.waitUntil(20_000) { textDa("Anfrage an ${b.name} gesendet.") }
        regel.onNodeWithTag("mitglied-aktion").assertTextContains("Angefragt")

        // B accepts: „Angefragt“ becomes „Chat öffnen“ in the open dialog.
        bis("B has the request", listOf(b)) { stand(b, c) is Mitgliedsstand.FragtAn }
        lauf { b.k.anfrageAnnehmen((stand(b, c) as Mitgliedsstand.FragtAn).anfrage) }
        bis("C has the contact", listOf(c, b)) { stand(c, b) is Mitgliedsstand.Kontakt }
        regel.waitUntil(20_000) { textDa("Chat öffnen") }
        regel.onNodeWithTag("mitglied-aktion").performClick()
        regel.waitForIdle()
        assertEquals(listOf<Ziel>(Ziel.Chat((lauf { stand(c, b) } as Mitgliedsstand.Kontakt).chat)), ziele.toList())

        // B types in the group: bubble at C, becomes the message; typing again and stopping removes it.
        lauf { b.k.tippen(g, true) }
        regel.waitUntil(20_000) { da("tippblase") }
        regel.onNodeWithTag("tippblase").assertIsDisplayed()
        lauf { b.k.senden(g, "Fertig getippt", false) }
        regel.waitUntil(20_000) { textDa("Fertig getippt") && !da("tippblase") }
        regel.onNodeWithText("Fertig getippt").assertIsDisplayed()
        Thread.sleep(3_000)
        lauf { b.k.tippen(g, true) }
        regel.waitUntil(20_000) { da("tippblase") }
        lauf { b.k.tippen(g, false) }
        regel.waitUntil(20_000) { !da("tippblase") }
        val texte = lauf { c.k.nachrichten(g).filter { !it.system }.map { it.text } }
        assertEquals("the bubble is never stored", listOf("Hallo Runde", "Hallo cara", "Fertig getippt"), texte)

        // Typing alone counts as nothing: B has the chat closed, C types, B's unread count stays.
        suspend fun ungelesen(x: Konto) = x.k.chats().first { it.gruppe == g }.ungelesen
        bis("B has everything", listOf(b)) { b.k.nachrichten(g).any { it.text == "Fertig getippt" } }
        val vorher = lauf { ungelesen(b) }
        val zeilenVorher = lauf { b.k.nachrichten(g).size }
        lauf { c.k.tippen(g, true) }
        regel.waitUntil(20_000) { b.k.tipptGerade(g) == listOf(c.name) }
        lauf { b.k.eingangAbholen(); b.k.synchronisieren() }
        assertEquals("typing is not unread", vorher, lauf { ungelesen(b) })
        assertEquals("typing is not stored", zeilenVorher, lauf { b.k.nachrichten(g).size })
        lauf { c.k.tippen(g, false) }
        regel.waitUntil(20_000) { b.k.tipptGerade(g).isEmpty() }

        // „Lesebestätigungen“ off at C: no bubble at C although B types, and A still sees B typing.
        lauf { c.k.quittungenSetzen(false) }
        Thread.sleep(3_000)
        lauf { b.k.tippen(g, true) }
        regel.waitUntil(20_000) { b.name in a.k.tipptGerade(g) }
        val frist = System.nanoTime() + 3_000_000_000
        while (System.nanoTime() < frist) {
            regel.waitForIdle()
            assertFalse("no bubble with receipts off", da("tippblase"))
            Thread.sleep(100)
        }
        assertEquals(emptyList<String>(), c.k.tipptGerade(g))
        alle.forEach { it.app.klient?.close() }
    }
}
