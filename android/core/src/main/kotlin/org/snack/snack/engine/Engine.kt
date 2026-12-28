package org.snack.snack.engine

import java.util.concurrent.CountDownLatch
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.TimeUnit
import java.util.concurrent.locks.ReentrantReadWriteLock
import kotlin.concurrent.read
import kotlin.concurrent.write

sealed interface Event {
    class OfSession(val session: Session) : Event
    class OfSidebar(val sidebar: Sidebar) : Event
    class OfConversation(val conversation: Conversation) : Event
    class OfTranscript(val update: TranscriptUpdate) : Event
    class OfMembers(val members: Members) : Event
    class OfComposer(val update: ComposerUpdate) : Event
    class OfFind(val find: Find) : Event
    class OfAlert(val alert: Alert) : Event
    class OpenUrl(val url: String) : Event
    class Copy(val text: String) : Event
    class Scroll(val target: ScrollTarget) : Event
    class Stopped(val error: String?) : Event

    /** An event could not be read. It must not happen, but if it does the app
     * is out of date until everything is sent again. */
    data object Unreadable : Event
}

/** What the engine asks the phone for. Called on threads of their own. */
interface Services {
    sealed interface Answer {
        class Done(val secret: String = "") : Answer
        data object NotFound : Answer
        class Failed(val reason: String) : Answer
    }

    data class Record(val host: String, val port: Int, val priority: Int, val weight: Int)

    fun secret(service: String, user: String): Answer
    fun saveSecret(service: String, user: String, secret: String): Answer
    fun deleteSecret(service: String, user: String): Answer

    /** Calls [done] once, on any thread: with the records, with none if there
     * are none, or with null if nobody answered. */
    fun lookup(name: String, done: (List<Record>?) -> Unit)

    /** [text] can name people and rooms. */
    fun log(level: Int, target: String, text: String)
}

class EngineException(message: String) : Exception(message)

/**
 * The Rust engine. Events are read on its thread, so that long transcripts do
 * not hold up the app; [deliver] is called there too and must return at once.
 *
 * The native library must be loaded before.
 */
class Engine(data: String, cache: String, private val services: Services, private val deliver: (Event) -> Unit) {
    /** Held to read while the handle is used, and to write to take it away. */
    private val lock = ReentrantReadWriteLock()
    private var handle = 0L

    /** Requests can come before the engine that must be named in the answer. */
    private val started = CountDownLatch(1)
    private val ended = CountDownLatch(1)
    private val requests: ExecutorService = Executors.newFixedThreadPool(2) { Thread(it, "snack-requests").apply { isDaemon = true } }

    init {
        if (Native.version() != Native.VERSION) { requests.shutdown(); throw EngineException("The app and its engine do not fit together.") }
        val config = Json.encode(mapOf("data_dir" to data, "cache_dir" to cache, "log" to "info"))
        val error = arrayOfNulls<ByteArray>(1)
        val new = Native.start(config.toByteArray(), { kind, bytes -> receive(kind, bytes) }, error)
        lock.write { handle = new }
        started.countDown()
        if (new == 0L) {
            requests.shutdown()
            throw EngineException(error[0]?.decodeToString() ?: "Snack could not start.")
        }
    }

    fun send(action: String, vararg fields: Pair<String, Any?>) = send(mapOf("a" to action, *fields))

    /** Sends an action, for example a button's. */
    fun send(action: Any?) {
        val data = Json.encode(action).toByteArray()
        val result = lock.read { if (handle == 0L) return else Native.send(handle, data) }
        data.fill(0)
        // Never log the action: it can hold a password or a message.
        if (result != 0) services.log(1, "app", "An action was refused: $result")
    }

    /**
     * Waits until the engine has saved and disconnected; it does nothing
     * afterwards. Never on the main thread: it can take some seconds.
     */
    fun shutDown() {
        lock.read { if (handle != 0L) Native.stop(handle) else return }
        // On its way out the engine may still ask for something, so requests
        // are answered until it has ended.
        ended.await()
        val old = lock.write { handle.also { handle = 0 } }
        requests.shutdown()
        // Not under the lock: this waits for callbacks, which may want it.
        if (old != 0L) Native.free(old)
    }

    private fun reply(request: Long, status: Int, data: ByteArray? = null) {
        lock.read { if (handle != 0L) Native.reply(handle, request, status, data) }
        data?.fill(0)
    }

    /** On any thread. Nothing may be thrown from here. */
    private fun receive(kind: Int, bytes: ByteArray?) {
        try {
            if (bytes == null) throw JsonException("No memory")
            read(kind, Fields.parse(bytes.decodeToString()))
        } catch (error: Throwable) {
            // Only the kind of error: its message could quote private text.
            try {
                services.log(1, "app", "Event $kind could not be read: ${error.javaClass.simpleName}")
                if (kind < 12) deliver(Event.Unreadable) else if (kind == 13) deliver(Event.Stopped(null))
            } catch (_: Throwable) { /* Nobody is left to tell. */ }
        } finally {
            if (kind == 13) ended.countDown()
        }
    }

    private fun read(kind: Int, fields: Fields) {
        when (kind) {
            1 -> deliver(Event.OfSession(Session.read(fields)))
            2 -> deliver(Event.OfSidebar(Sidebar.read(fields)))
            3 -> deliver(Event.OfConversation(Conversation.read(fields)))
            4 -> deliver(Event.OfTranscript(TranscriptUpdate.read(fields)))
            5 -> deliver(Event.OfMembers(Members.read(fields)))
            6 -> deliver(Event.OfComposer(ComposerUpdate.read(fields)))
            7 -> deliver(Event.OfFind(Find.read(fields)))
            8 -> deliver(Event.OfAlert(Alert(fields.text("conversation"), fields.text("title"), fields.text("body"))))
            9 -> deliver(Event.OpenUrl(fields.text("url")))
            10 -> deliver(Event.Copy(fields.text("text")))
            11 -> deliver(Event.Scroll(ScrollTarget(fields.long("view"), fields.textOrNull("row"), fields.textOrNull("token"))))
            12 -> services.log(fields.int("level"), fields.text("target"), fields.text("text"))
            13 -> deliver(Event.Stopped(fields.textOrNull("error")))
            20, 21, 22 -> request(fields) { number ->
                val (service, user) = Pair(fields.text("service"), fields.text("user"))
                val answer = when (kind) {
                    20 -> services.secret(service, user)
                    21 -> services.saveSecret(service, user, fields.text("secret"))
                    else -> services.deleteSecret(service, user)
                }
                when (answer) {
                    is Services.Answer.Done -> reply(number, 0, answer.secret.toByteArray())
                    Services.Answer.NotFound -> reply(number, 1)
                    is Services.Answer.Failed -> reply(number, 2, answer.reason.toByteArray())
                }
            }
            23 -> request(fields) { number ->
                services.lookup(fields.text("name")) { records ->
                    if (records == null) reply(number, 2)
                    else reply(number, 0, Json.encode(records.map {
                        mapOf("host" to it.host, "port" to it.port, "priority" to it.priority, "weight" to it.weight)
                    }).toByteArray())
                }
            }
        }
    }

    /** Answers a request away from the engine's thread, in any case. */
    private fun request(fields: Fields, answer: (Long) -> Unit) {
        val number = fields.long("request")
        try {
            requests.execute {
                started.await()
                try { answer(number) } catch (error: Exception) {
                    services.log(1, "app", "A request failed: ${error.javaClass.simpleName}")
                    reply(number, 2)
                }
            }
        } catch (_: RejectedExecutionException) { /* It has ended. */ }
    }

    /** For tests: whether nothing is left running. */
    internal fun isGone() = requests.awaitTermination(5, TimeUnit.SECONDS)
}
