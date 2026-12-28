package org.snack.snack.phone

import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.ApplicationInfo
import android.net.DnsResolver
import android.os.Build
import android.os.CancellationSignal
import android.os.Handler
import android.os.Looper
import android.util.Log
import org.snack.snack.engine.Dns
import org.snack.snack.engine.Services
import java.util.concurrent.Executor
import java.util.concurrent.atomic.AtomicBoolean

/** Answers the engine with what Android offers. */
class Phone(context: Context) : Services {
    private val secrets = Secrets(context)
    private val timer = Handler(Looper.getMainLooper())
    private val resolver = if (Build.VERSION.SDK_INT >= 37) DnsResolver(context, Looper.getMainLooper()) else @Suppress("DEPRECATION") DnsResolver.getInstance()
    private val isDebuggable = context.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0

    override fun secret(service: String, user: String) = secrets.get(service, user)
    override fun saveSecret(service: String, user: String, secret: String) = secrets.set(service, user, secret)
    override fun deleteSecret(service: String, user: String) = secrets.delete(service, user)

    /** Asks the system's resolver, which knows the nameservers of the current
     * network and VPN, and Private DNS. */
    @SuppressLint("WrongConstant") // Raw queries take any type; only the common ones have a name.
    override fun lookup(name: String, done: (List<Services.Record>?) -> Unit) {
        val answered = AtomicBoolean()
        val cancel = CancellationSignal()
        fun finish(records: List<Services.Record>?) { if (answered.compareAndSet(false, true)) { timer.removeCallbacksAndMessages(cancel); done(records) } }
        val direct = Executor { it.run() }
        timer.postDelayed({ cancel.cancel(); finish(null) }, cancel, TIMEOUT)
        try {
            resolver.rawQuery(null, name.removeSuffix("."), DnsResolver.CLASS_IN, SRV, DnsResolver.FLAG_EMPTY, direct, cancel,
                object : DnsResolver.Callback<ByteArray> {
                    override fun onAnswer(answer: ByteArray, code: Int) = finish(Dns.srv(answer))
                    override fun onError(error: DnsResolver.DnsException) = finish(null)
                })
        } catch (_: RuntimeException) { finish(null) }
    }

    /**
     * Lines can name people and rooms, so the system's log gets only what kind
     * they are. The text is shown by a debug build, and only after
     * `adb shell setprop log.tag.snack DEBUG`.
     */
    override fun log(level: Int, target: String, text: String) {
        val priority = when (level) { 1 -> Log.ERROR; 2 -> Log.WARN; 3 -> Log.INFO; else -> Log.DEBUG }
        when {
            target == "app" -> Log.println(priority, TAG, text)
            isDebuggable && Log.isLoggable(TAG, Log.DEBUG) -> Log.println(priority, TAG, "$target: $text")
            level <= 2 -> Log.println(priority, TAG, "$target: a message (hidden)")
        }
    }

    private companion object {
        const val TAG = "snack"
        const val SRV = 33
        const val TIMEOUT = 8_000L
    }
}
