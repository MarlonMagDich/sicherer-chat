package de.marlonmagdich.chat

import android.os.Bundle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.LaunchedEffect
import androidx.fragment.app.FragmentActivity
import de.marlonmagdich.chat.ansichten.Wurzel
import de.marlonmagdich.chat.dienste.Geraeteeinstellungen
import de.marlonmagdich.chat.gestaltung.SichererChatThema
import de.marlonmagdich.chat.gestaltung.TastaturOhneLernen

/** The only activity; FragmentActivity because BiometricPrompt needs one. */
class Hauptaktivitaet : FragmentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        // Screen protection before the first frame, so not even the first frame can be captured.
        Geraeteeinstellungen.laden(this, pruefen = BuildConfig.TESTSERVER.isEmpty())
        Geraeteeinstellungen.anwenden(this)
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val app = Anwendung.von(this).app
        app.starten()
        setContent {
            val schutz = Geraeteeinstellungen.bildschirmschutz
            LaunchedEffect(schutz) { Geraeteeinstellungen.anwenden(this@Hauptaktivitaet) }
            SichererChatThema {
                TastaturOhneLernen { Wurzel(app) }
            }
        }
    }
}
