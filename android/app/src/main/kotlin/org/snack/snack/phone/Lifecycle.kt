package org.snack.snack.phone

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.Network
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import org.snack.snack.AppModel

/** Tells the engine what the system does to the app: it is stopped soon after
 * it leaves the screen, unless StayConnected runs, and networks come and go. */
class Lifecycle(private val context: Context, private val model: AppModel) {
    private val main = Handler(Looper.getMainLooper())
    private val connectivity = context.getSystemService(ConnectivityManager::class.java)
    private var network: Network? = null
    private var left = 0L
    /** Whether the engine was told to disconnect. */
    private var paused = false
    private val pause = Runnable { paused = true; model.send("pause") }

    fun start() {
        // The first report is how things are, not a change.
        network = connectivity.activeNetwork
        connectivity.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(new: Network) {
                if (new != network) {
                    if (StayConnected.running != null) StayConnected.keepAwake(context)
                    model.send("network")
                }
                network = new
            }

            override fun onLost(old: Network) { network = null }
        }, main)
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                if (intent.action == Intent.ACTION_TIMEZONE_CHANGED) model.send("time_zone")
                model.timesChanged()
            }
        }
        val changes = IntentFilter().apply {
            for (action in listOf(Intent.ACTION_TIMEZONE_CHANGED, Intent.ACTION_TIME_CHANGED, Intent.ACTION_DATE_CHANGED)) addAction(action)
        }
        if (Build.VERSION.SDK_INT >= 33) context.registerReceiver(receiver, changes, Context.RECEIVER_NOT_EXPORTED)
        else context.registerReceiver(receiver, changes)
    }

    fun enteredBackground() {
        if (left != 0L) return
        left = SystemClock.elapsedRealtime()
        model.send("background")
        if (StayConnected.running == null) planPause()
    }

    /** The service started the app, or it runs along with it already. */
    fun startedWithoutScreen() {
        if (model.isRunning) return
        model.start()
        enteredBackground()
    }

    /** Nothing keeps the app alive any more. */
    fun stayEnded() { if (left != 0L && !paused) planPause() }

    private fun planPause() {
        main.removeCallbacks(pause)
        // Until then messages still arrive and can alert. Then the connection is
        // closed properly, instead of leaving the server with a dead one: from
        // version 14 on, Android freezes an app after ten seconds.
        main.postDelayed(pause, if (Build.VERSION.SDK_INT >= 34) 8_000 else 20_000)
    }

    fun enteredForeground() {
        main.removeCallbacks(pause)
        if (left == 0L) return
        // A connection that was kept only has to be checked.
        val away = if (StayConnected.running != null && !paused) 0 else SystemClock.elapsedRealtime() - left
        left = 0
        paused = false
        model.send("foreground", "away_ms" to away)
        model.updateStay()
    }
}
