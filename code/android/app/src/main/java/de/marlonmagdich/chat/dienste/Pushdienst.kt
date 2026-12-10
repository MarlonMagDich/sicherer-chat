package de.marlonmagdich.chat.dienste

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import com.google.firebase.FirebaseApp
import com.google.firebase.FirebaseOptions
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import de.marlonmagdich.chat.Anwendung
import de.marlonmagdich.chat.BuildConfig
import de.marlonmagdich.chat.Hauptaktivitaet
import de.marlonmagdich.chat.R
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch

/**
 * FCM (D-22): the server sends a data message without any content; it only wakes the app,
 * which fetches over Tor and shows the fixed text „Neue Nachricht“ – never a sender, chat or text.
 */
class Pushdienst : FirebaseMessagingService() {
    private val bereich = MainScope()

    override fun onNewToken(token: String) {
        bereich.launch { (application as Anwendung).app.pushTokenErhalten(token) }
    }

    override fun onMessageReceived(message: RemoteMessage) {
        zeigen(this)
        bereich.launch { (application as Anwendung).app.geweckt() }
    }

    companion object {
        private const val KANAL = "nachrichten"

        /** Firebase values are set at build time (CI from the vault); empty → push off. */
        val eingerichtet: Boolean get() = BuildConfig.FCM_APP_ID.isNotEmpty() && BuildConfig.FCM_API_KEY.isNotEmpty()

        /** Starts Firebase by hand (no google-services.json) and hands the token to the core. */
        fun starten(c: Context, token: (String) -> Unit) {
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
            FirebaseMessaging.getInstance().token.addOnSuccessListener { token(it) }
        }

        /** Notification „Neue Nachricht“ (content-free, like the iOS APNs text). */
        fun zeigen(c: Context) {
            if (ContextCompat.checkSelfPermission(c, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return
            val nm = c.getSystemService(NotificationManager::class.java)
            // Lock screen: only the fixed text, never a chat name (there is none to show, BA-25 T03).
            nm.createNotificationChannel(
                NotificationChannel(KANAL, "Nachrichten", NotificationManager.IMPORTANCE_HIGH).apply {
                    lockscreenVisibility = android.app.Notification.VISIBILITY_PUBLIC
                },
            )
            val oeffnen = PendingIntent.getActivity(
                c, 0, Intent(c, Hauptaktivitaet::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            val n = NotificationCompat.Builder(c, KANAL)
                .setSmallIcon(R.drawable.ic_benachrichtigung)
                .setContentTitle(c.getString(R.string.app_name))
                .setContentText("Neue Nachricht")
                .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
                .setAutoCancel(true)
                .setContentIntent(oeffnen)
                .build()
            try {
                NotificationManagerCompat.from(c).notify(1, n)
            } catch (_: SecurityException) {
            }
        }
    }
}
