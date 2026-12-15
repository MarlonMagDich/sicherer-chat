package de.marlonmagdich.chat

import android.app.Activity
import android.os.Build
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
    /** Android 14+: a screenshot was taken while FLAG_SECURE is off (AE-20). */
    private val bildschirmfoto: Any? =
        if (Build.VERSION.SDK_INT >= 34) Activity.ScreenCaptureCallback { Anwendung.von(this).app.bildschirmfotoGemacht() } else null

    override fun onStart() {
        super.onStart()
        if (Build.VERSION.SDK_INT >= 34) registerScreenCaptureCallback(mainExecutor, bildschirmfoto as Activity.ScreenCaptureCallback)
    }

    override fun onStop() {
        if (Build.VERSION.SDK_INT >= 34) unregisterScreenCaptureCallback(bildschirmfoto as Activity.ScreenCaptureCallback)
        super.onStop()
    }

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
            LaunchedEffect(schutz) {
                Geraeteeinstellungen.anwenden(this@Hauptaktivitaet)
                // Peer warning (AE-20): every chat learns whether screenshots are blocked here.
                app.schutzstatusMelden(schutz)
            }
            SichererChatThema {
                TastaturOhneLernen { Wurzel(app) }
            }
        }
    }
}
