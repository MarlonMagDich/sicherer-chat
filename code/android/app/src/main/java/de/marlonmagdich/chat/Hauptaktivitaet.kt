package de.marlonmagdich.chat

import android.os.Bundle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.fragment.app.FragmentActivity
import de.marlonmagdich.chat.ansichten.Wurzel
import de.marlonmagdich.chat.gestaltung.SichererChatThema

/** The only activity; FragmentActivity because BiometricPrompt needs one. */
class Hauptaktivitaet : FragmentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val app = Anwendung.von(this).app
        app.starten()
        setContent {
            SichererChatThema {
                Wurzel(app)
            }
        }
    }
}
