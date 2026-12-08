import uniffi.klient.*
import kotlinx.coroutines.runBlocking

fun main() {
    println("version=" + kernVersion())
    val v = passphraseErzeugen()
    println("woerter=" + v.woerter.size + " staerke=" + passphraseStaerke(v.text).stufe)
    println("bereit=" + runBlocking { bereit() })
    val dir = kotlin.io.path.createTempDirectory().toString()
    val k = Klient.neu("https://chat.marlonmagdich.de", null, dir, null, null, null)
    println("eingerichtet=" + k.eingerichtet())
    try { runBlocking { k.benutzername() } } catch (e: KlientFehler.Gesperrt) { println("fehler=" + e.text) }
}
