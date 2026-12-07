package de.marlonmagdich.chat;

import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Intent;
import androidx.core.app.NotificationCompat;
import androidx.core.app.NotificationManagerCompat;
import com.capacitorjs.plugins.pushnotifications.PushNotificationsPlugin;
import com.google.firebase.messaging.FirebaseMessagingService;
import com.google.firebase.messaging.RemoteMessage;

/**
 * FCM wake-ups (D-22): the data message carries nothing, so the only thing to show is the
 * generic „Neue Nachricht“. The app fetches and decrypts on its own once opened. Replaces the
 * push plugin's service (removed in the manifest); token updates are still handed to it.
 */
public class WeckDienst extends FirebaseMessagingService {

    static final String KANAL = "nachrichten";
    static final int KENNUNG = 1;
    /** Set by MainActivity: no notification while the app is visible (it is online anyway). */
    static volatile boolean sichtbar = false;

    @Override
    public void onNewToken(String token) {
        PushNotificationsPlugin.onNewToken(token);
    }

    @Override
    public void onMessageReceived(RemoteMessage nachricht) {
        if (sichtbar) return;
        NotificationManager nm = getSystemService(NotificationManager.class);
        if (nm.getNotificationChannel(KANAL) == null) {
            nm.createNotificationChannel(new NotificationChannel(KANAL, getString(R.string.kanal_nachrichten), NotificationManager.IMPORTANCE_HIGH));
        }
        Intent oeffnen = new Intent(this, MainActivity.class).setFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        PendingIntent pi = PendingIntent.getActivity(this, 0, oeffnen, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        NotificationCompat.Builder b = new NotificationCompat.Builder(this, KANAL)
            .setSmallIcon(R.drawable.ic_benachrichtigung)
            .setContentTitle(getString(R.string.app_name))
            .setContentText(getString(R.string.neue_nachricht))
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setOnlyAlertOnce(false)
            .setAutoCancel(true)
            .setContentIntent(pi);
        try {
            NotificationManagerCompat.from(this).notify(KENNUNG, b.build());
        } catch (SecurityException e) {
            // Notification permission revoked: nothing to show.
        }
    }
}
