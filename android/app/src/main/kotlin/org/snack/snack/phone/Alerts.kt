package org.snack.snack.phone

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import org.snack.snack.MainActivity
import org.snack.snack.R
import org.snack.snack.engine.Alert

/** Notifications: one for each conversation, with its last messages. */
class Alerts(private val context: Context) {
    private val manager = context.getSystemService(NotificationManager::class.java)
    private val lines = HashMap<String, List<String>>()

    init { manager.createNotificationChannel(NotificationChannel(CHANNEL, "Messages", NotificationManager.IMPORTANCE_HIGH)) }

    fun show(alert: Alert) {
        // Swiped away, it starts again.
        if (manager.activeNotifications.none { it.tag == alert.conversation }) lines.remove(alert.conversation)
        val recent = (lines[alert.conversation].orEmpty() + alert.body).takeLast(6)
        lines[alert.conversation] = recent
        val open = Intent(context, MainActivity::class.java).setAction(OPEN).putExtra(CONVERSATION, alert.conversation)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            // Without a name of its own, one conversation's would replace another's.
            .setIdentifier(alert.conversation)
        val pending = PendingIntent.getActivity(context, 0, open, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        val locked = builder().setContentTitle("Snack").setContentText("New message").build()
        val alerted = builder().setContentTitle(alert.title).setContentText(alert.body)
            .setStyle(Notification.BigTextStyle().bigText(recent.joinToString("\n")))
            .setContentIntent(pending).setAutoCancel(true).setCategory(Notification.CATEGORY_MESSAGE)
            // What a locked screen shows if the user hides private content.
            .setVisibility(Notification.VISIBILITY_PRIVATE).setPublicVersion(locked).build()
        manager.notify(alert.conversation, 1, alerted)
    }

    private fun builder() = Notification.Builder(context, CHANNEL).setSmallIcon(R.drawable.alert).setColor(context.getColor(R.color.accent))

    /** The conversation is on screen now. */
    fun clear(conversation: String) {
        lines.remove(conversation)
        manager.cancel(conversation, 1)
    }

    fun clearAll() {
        lines.clear()
        manager.cancelAll()
    }

    companion object {
        private const val CHANNEL = "messages"
        const val OPEN = "org.snack.snack.OPEN"
        const val CONVERSATION = "conversation"
    }
}
