package de.marlonmagdich.chat

import android.app.Activity
import android.content.Context
import android.content.Intent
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
        if (savedInstanceState == null) {
            mitteilungPruefen(intent)
            linkPruefen(intent)
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        mitteilungPruefen(intent)
        linkPruefen(intent)
    }

    /** Opened by a tap on „Neue Nachricht“ (AE-23): an already open chat reloads. */
    private fun mitteilungPruefen(i: Intent?) {
        if (i?.getBooleanExtra(AUS_MITTEILUNG, false) == true) Anwendung.von(this).app.mitteilungGetippt()
    }

    /** Opened by an invite link (FE-15); not again when the app is reopened from the recent apps. */
    private fun linkPruefen(i: Intent?) {
        if (i?.action != Intent.ACTION_VIEW || i.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return
        i.dataString?.let { Anwendung.von(this).app.linkErhalten(it) }
    }

    companion object {
        private const val AUS_MITTEILUNG = "aus_mitteilung"

        /** Intent of the notification: brings the running activity to the front. */
        fun ausMitteilung(c: Context): Intent = Intent(c, Hauptaktivitaet::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP).putExtra(AUS_MITTEILUNG, true)
    }
}
