package org.snack.snack.phone

import android.annotation.SuppressLint
import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.IBinder
import android.os.PowerManager
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import org.snack.snack.MainActivity
import org.snack.snack.R
import org.snack.snack.SnackApp

/**
 * Keeps the app and its connection alive while the app is not in use, so that
 * messages can alert. Android demands a notification for that. It runs while an
 * account is connected and the user wants it; AppModel starts and stops it.
 */
class StayConnected : Service() {
    private var reconnecting = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        val channel = NotificationChannel(CHANNEL, "Connection", NotificationManager.IMPORTANCE_LOW).apply { setShowBadge(false) }
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, id: Int): Int {
        val app = application as SnackApp
        // The system may refuse when it starts this by itself.
        try { startForeground(NOTIFICATION, notification()) } catch (_: IllegalStateException) {
            Log.w("snack", "Android does not let Snack stay connected now")
            stopSelf()
            return START_NOT_STICKY
        }
        running = this
        active(this, true)
        // After a restart of the phone or of the app there is no screen.
        app.life.startedWithoutScreen()
        if (intent?.action == CHECK) { keepAwake(this); app.model.send("network") }
        planCheck()
        // It may have been turned off or logged out before it got here.
        app.model.updateStay()
        return START_STICKY
    }

    override fun onDestroy() {
        super.onDestroy()
        if (running === this) running = null
        getSystemService(AlarmManager::class.java).cancel(check())
        (application as SnackApp).life.stayEnded()
    }

    fun show(reconnecting: Boolean) {
        if (this.reconnecting == reconnecting) return
        this.reconnecting = reconnecting
        getSystemService(NotificationManager::class.java).notify(NOTIFICATION, notification())
    }

    private fun notification(): Notification {
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_IMMUTABLE)
        return Notification.Builder(this, CHANNEL).setSmallIcon(R.drawable.alert).setColor(getColor(R.color.accent))
            .setContentTitle(if (reconnecting) "Reconnecting…" else "Staying connected").setContentIntent(open)
            .setOngoing(true).setShowWhen(false).setCategory(Notification.CATEGORY_SERVICE).build()
    }

    private fun check() = PendingIntent.getForegroundService(this, 1, Intent(this, StayConnected::class.java).setAction(CHECK), PendingIntent.FLAG_IMMUTABLE)

    /** The engine's own timers stand still while the phone sleeps, and routers
     * forget connections that are silent for long. */
    private fun planCheck() = getSystemService(AlarmManager::class.java)
        .setAndAllowWhileIdle(AlarmManager.ELAPSED_REALTIME_WAKEUP, SystemClock.elapsedRealtime() + CHECK_EVERY, check())

    /** Starts it again after the phone or the app was started anew. */
    class Restart : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.action != Intent.ACTION_BOOT_COMPLETED && intent.action != Intent.ACTION_MY_PACKAGE_REPLACED) return
            if (isWanted(context) && settings(context).getBoolean(ACTIVE, false)) start(context)
        }
    }

    companion object {
        private const val CHANNEL = "connection"
        private const val NOTIFICATION = 2
        private const val CHECK = "org.snack.snack.CHECK"
        private const val CHECK_EVERY = 15 * 60_000L
        private const val WANTED = "stay connected"
        private const val ACTIVE = "was connected"
        private const val ASKED = "asked to run"

        /** The one that runs. Main thread only. */
        var running: StayConnected? = null; private set

        private fun settings(context: Context) = context.getSharedPreferences("app", Context.MODE_PRIVATE)

        fun isWanted(context: Context) = settings(context).getBoolean(WANTED, true)
        fun want(context: Context, on: Boolean) = settings(context).edit().putBoolean(WANTED, on).apply()
        private fun active(context: Context, on: Boolean) = settings(context).edit().putBoolean(ACTIVE, on).apply()

        fun start(context: Context) {
            if (running != null) return
            // Not allowed from the background, unless the battery limits are off.
            try { context.startForegroundService(Intent(context, StayConnected::class.java)) }
            catch (_: IllegalStateException) { Log.w("snack", "Android does not let Snack stay connected now") }
        }

        fun stop(context: Context) {
            active(context, false)
            running?.stopSelf()
        }

        /** Lets the engine finish something before the phone sleeps again. */
        fun keepAwake(context: Context) {
            context.getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "snack:check").acquire(30_000)
        }

        /** Asks to be left out of the battery limits, which cut the connection
         * of a sleeping phone. Without [again] only once. */
        @SuppressLint("BatteryLife") // The rule is Google Play's; chat apps without its push may ask.
        fun askToRun(context: Context, again: Boolean = false) {
            if (!isWanted(context) || context.getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(context.packageName)) return
            if (!again && settings(context).getBoolean(ASKED, false)) return
            settings(context).edit().putBoolean(ASKED, true).apply()
            try { context.startActivity(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:${context.packageName}"))) }
            catch (_: RuntimeException) { /* Some phones have no such question. */ }
        }
    }
}
