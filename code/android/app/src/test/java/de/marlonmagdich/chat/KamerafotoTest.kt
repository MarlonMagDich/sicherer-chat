package de.marlonmagdich.chat

import de.marlonmagdich.chat.ansichten.Kamerafoto
import de.marlonmagdich.chat.ansichten.Sprachaufnahme
import de.marlonmagdich.chat.ansichten.Temporaer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/** BA-31: the camera's temporary photo lives only in cache/kamera/ and is wiped. */
@RunWith(RobolectricTestRunner::class)
class KamerafotoTest {
    @Test
    fun nurImCacheUndGeloescht() {
        val c = RuntimeEnvironment.getApplication()
        val alt = Kamerafoto.neu(c).apply { writeBytes(ByteArray(1000) { 7 }) }
        val neu = Kamerafoto.neu(c)
        // Leftovers of an earlier capture are gone before the next one.
        assertFalse(alt.exists())
        assertTrue(neu.canonicalPath.startsWith(c.cacheDir.canonicalPath + "/kamera/"))
        neu.writeBytes(ByteArray(70_000) { 9 })
        Kamerafoto.loeschen(neu)
        assertFalse(neu.exists())
        assertEquals(0, Kamerafoto.ordner(c).listFiles()?.size ?: 0)
        Kamerafoto.loeschen(null)
    }

    @Test
    fun resteBeimStartWeg() {
        val c = RuntimeEnvironment.getApplication()
        val foto = Kamerafoto.neu(c).apply { writeBytes(ByteArray(10) { 1 }) }
        val ton = Sprachaufnahme.neueDatei(c).apply { writeBytes(ByteArray(10) { 2 }) }
        assertTrue(ton.canonicalPath.startsWith(c.cacheDir.canonicalPath + "/sprache/"))
        Temporaer.aufraeumen(c)
        assertFalse(foto.exists() || ton.exists())
    }
}
