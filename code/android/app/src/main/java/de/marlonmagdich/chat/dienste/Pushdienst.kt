package de.marlonmagdich.chat.dienste

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioAttributes
import android.media.RingtoneManager
import android.net.Uri
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import com.google.firebase.FirebaseApp
import com.google.firebase.FirebaseOptions
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import de.marlonmagdich.chat.Anwendung
import de.marlonmagdich.chat.BuildConfig
import de.marlonmagdich.chat.Hauptaktivitaet
import de.marlonmagdich.chat.R
import de.marlonmagdich.chat.logik.Benachrichtigungen
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeoutOrNull

/**
 * FCM (D-22): the server sends a data message without any content; it only wakes the app,
 * which fetches over Tor and shows the fixed text „Neue Nachricht“ – never a sender, chat or text.
 */
class Pushdienst : FirebaseMessagingService() {
    private val bereich = MainScope()

    override fun onNewToken(token: String) {
        bereich.launch { (application as Anwendung).app.pushTokenErhalten(token) }
    }

    /**
     * Runs on a worker thread; the process may be killed after returning, so the fetch runs
     * blocking. See [empfangen].
     */
    override fun onMessageReceived(message: RemoteMessage) {
        if (!Benachrichtigungen.an) return
        val app = (application as Anwendung).app
        val offenImBild = app.entsperrt &&
            ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)
        runBlocking { empfangen(this@Pushdienst, offenImBild) { app.geweckt() } }
    }

    companion object {
        private const val WARTEZEIT_MS = 15_000L

        /**
         * Shows first, then fetches (FE-14): the fetch over Tor can take longer than Android lets the
         * process live, and the notification was lost with it. The server pushes only for new messages
         * in chats that are not muted (D-37, D-43). Only with the unlocked app on screen does the core
         * still decide, after the fetch; no answer in time → show.
         */
        internal suspend fun empfangen(c: Context, offenImBild: Boolean, abholen: suspend () -> Boolean) {
            if (!offenImBild) zeigen(c)
            val neu = withTimeoutOrNull(WARTEZEIT_MS) { abholen() } ?: true
            if (offenImBild && neu) zeigen(c)
        }

        /** Firebase values are set at build time (CI from the vault); empty → push off. */
        val eingerichtet: Boolean get() = BuildConfig.FCM_APP_ID.isNotEmpty() && BuildConfig.FCM_API_KEY.isNotEmpty()

        /**
         * Starts Firebase by hand (no google-services.json) and hands the token to the core.
         * [fehler]: Google gave no token (no or restricted Google services, no network).
         */
        fun starten(c: Context, token: (String) -> Unit, fehler: () -> Unit) {
            if (!eingerichtet) return
            if (FirebaseApp.getApps(c).isEmpty()) {
                FirebaseApp.initializeApp(
                    c,
                    FirebaseOptions.Builder()
                        .setProjectId(BuildConfig.FCM_PROJEKT)
                        .setApplicationId(BuildConfig.FCM_APP_ID)
                        .setApiKey(BuildConfig.FCM_API_KEY)
                        .setGcmSenderId(BuildConfig.FCM_ABSENDER)
                        .build(),
                )
            }
            FirebaseMessaging.getInstance().token.addOnSuccessListener { token(it) }.addOnFailureListener { fehler() }
        }

        /** Notification „Neue Nachricht“ (content-free, like the iOS APNs text). */
        fun zeigen(c: Context) = mitteilen(c, 1, "Neue Nachricht")

        /** Content-free notification [id] with a fixed [text]; a repeat of a visible one stays silent. */
        internal fun mitteilen(c: Context, id: Int, text: String, wiederholt: Boolean = false) {
            if (ContextCompat.checkSelfPermission(c, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return
            val nm = c.getSystemService(NotificationManager::class.java)
            val kanal = kanalAnlegen(c, nm)
            val oeffnen = PendingIntent.getActivity(
                c, 0, Hauptaktivitaet.ausMitteilung(c),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            val n = NotificationCompat.Builder(c, kanal)
                .setSmallIcon(R.drawable.ic_benachrichtigung)
                .setContentTitle(c.getString(R.string.app_name))
                .setContentText(text)
                .setStyle(NotificationCompat.BigTextStyle().bigText(text))
                .setOnlyAlertOnce(wiederholt)
                .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
                .setAutoCancel(true)
                .setContentIntent(oeffnen)
                .build()
            try {
                NotificationManagerCompat.from(c).notify(id, n)
            } catch (_: SecurityException) {
            }
        }

        /**
         * Channel for the current sound/vibration choice (BA-30): sound and vibration of a channel
         * are fixed once created, so each combination has its own id; the others (and the legacy
         * channel `nachrichten`) are deleted. Lock screen: only the fixed text (BA-25 T03).
         */
        private fun kanalAnlegen(c: Context, nm: NotificationManager): String {
            val id = Benachrichtigungen.kanal()
            Benachrichtigungen.veraltet(nm.notificationChannels.map { it.id }, id).forEach { nm.deleteNotificationChannel(it) }
            val kanal = NotificationChannel(id, "Nachrichten", NotificationManager.IMPORTANCE_HIGH).apply {
                lockscreenVisibility = android.app.Notification.VISIBILITY_PUBLIC
                val attribute = AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_NOTIFICATION)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                    .build()
                when (val k = Benachrichtigungen.klang(c.packageName)) {
                    is Benachrichtigungen.Klang.Datei -> setSound(Uri.parse(k.uri), attribute)
                    Benachrichtigungen.Klang.Standard -> setSound(RingtoneManager.getDefaultUri(RingtoneManager.TYPE_NOTIFICATION), attribute)
                    Benachrichtigungen.Klang.Stumm -> setSound(null, null)
                }
                enableVibration(Benachrichtigungen.vibration)
                if (!Benachrichtigungen.vibration) vibrationPattern = null
            }
            nm.createNotificationChannel(kanal)
            return id
        }
    }
}
