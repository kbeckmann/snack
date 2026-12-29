package org.snack.snack

import android.app.Application
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import org.snack.snack.chat.DraftState
import org.snack.snack.chat.ScrollAnchor
import org.snack.snack.engine.*
import org.snack.snack.phone.Alerts
import org.snack.snack.phone.Phone
import org.snack.snack.phone.StayConnected
import java.io.File
import kotlin.concurrent.thread

/** The engine's state as the app shows it, and the way to act on it. It lives
 * as long as the process; the activity comes and goes. Main thread only. */
class AppModel(private val app: Application) {
    enum class Part { SESSION, SIDEBAR, CONVERSATION, MEMBERS, FIND }

    /** The activity, while there is one. */
    interface Screen {
        fun changed(part: Part)
        fun transcriptChanged()
        fun composerChanged()
        fun scrollTo(target: ScrollTarget)
        fun showChat()
        fun openLink(link: String)
        fun copy(text: String)
        fun timesChanged()
    }

    var session = Session(); private set
    var sidebar = Sidebar(); private set
    var conversation = Conversation(); private set
    var members = Members(); private set
    var find = Find(); private set
    /** Why the engine is not running, if it should be. */
    var stopped: String? = null; private set
    val transcript = Transcript()
    val draft = DraftState()

    /** Where the messages were scrolled to, and in which conversation, when
     * the system took the last activity away. */
    var place: Pair<Long, ScrollAnchor>? = null

    var screen: Screen? = null
    var isVisible = false
        set(value) { field = value; clearAlert() }
    /** Whether a panel hides the messages, so that new ones are unread. */
    var isCovered = false
        set(value) {
            if (field == value) return
            field = value
            send("covered", "covered" to value)
            clearAlert()
        }

    private val main = Handler(Looper.getMainLooper())
    private val phone = Phone(app)
    private val alerts = Alerts(app)
    private var engine: Engine? = null
    /** Counts engines, so that events of an earlier one are dropped. */
    private var generation = 0
    /** Until the earlier engine is gone, no other can start. */
    private var ending: Thread? = null
    /** A conversation to open as soon as it is there: rooms have to be joined
     * first. Its alert started the app, or it was open when the system ended it. */
    private var wanted: Pair<String, Long>? = null

    val isRunning get() = engine != null

    /** Whether to stay connected while the app is not in use. */
    var staysConnected
        get() = StayConnected.isWanted(app)
        set(value) { StayConnected.want(app, value); updateStay() }

    /** Starts, stops or updates the service that keeps the connection. */
    fun updateStay() {
        val loggedOut = engine == null || session.phase == Session.Phase.LOGIN && !session.login.unlocking
        when {
            !staysConnected || loggedOut -> StayConnected.stop(app)
            session.phase == Session.Phase.CONNECTED -> StayConnected.start(app)
        }
        StayConnected.running?.show(session.reconnecting)
    }

    fun start() {
        if (engine != null) return
        generation++
        val generation = generation
        stopped = null
        try {
            ending?.join(100)
            System.loadLibrary("snack")
            engine = Engine(File(app.filesDir, "snack").path, File(app.cacheDir, "snack").path, phone) { event ->
                main.post { if (generation == this.generation) receive(event) }
            }
            // A new engine knows nothing yet.
            if (isCovered) send("covered", "covered" to true)
        } catch (error: EngineException) { stopped = error.message }
        catch (_: UnsatisfiedLinkError) { stopped = "Snack's engine does not run on this phone." }
        screen?.changed(Part.SESSION)
    }

    fun send(action: String, vararg fields: Pair<String, Any?>) { engine?.send(action, *fields) }

    /** Sends an action about the draft. */
    fun sendDraft(action: String, draft: Map<String, Any?>, vararg fields: Pair<String, Any?>) { engine?.send(mapOf("a" to action) + draft + fields) }

    fun press(button: EngineButton) { engine?.send(button.action) }

    fun open(row: Sidebar.Row) {
        when (row.kind) {
            Sidebar.Row.Kind.ROOM, Sidebar.Row.Kind.CHAT -> send("select", "jid" to row.jid)
            Sidebar.Row.Kind.EARLIER -> send("reopen", "jid" to row.jid)
            Sidebar.Row.Kind.PENDING -> { if (row.failed) send("retry_join", "jid" to row.jid); return }
        }
        screen?.showChat()
    }

    fun openWhenReady(jid: String) {
        wanted = Pair(jid, SystemClock.elapsedRealtime() + 30_000)
        openWanted()
    }

    private fun openWanted() {
        val (jid, until) = wanted ?: return
        if (session.phase != Session.Phase.CONNECTED) return
        if (SystemClock.elapsedRealtime() > until) { wanted = null; return }
        val row = sidebar.groups.firstNotNullOfOrNull { group -> group.rows.firstOrNull { it.jid == jid } } ?: return
        if (row.kind == Sidebar.Row.Kind.PENDING) return
        wanted = null
        open(row)
    }

    fun message(member: Members.Member) {
        send("member_chat", "view" to members.view, "name" to member.name, "jid" to (member.jid ?: return))
        screen?.showChat()
    }

    /** The system may empty the cache folder while the app is not running; the
     * engine then loads the image again. A damaged file stays as it is. */
    fun imageMissing(image: Row.Image) { if (!File(image.path).exists()) send("image_missing", "url" to image.url) }

    fun timesChanged() { screen?.timesChanged() }

    private fun clearAlert() { if (isVisible && !isCovered) conversation.jid?.let(alerts::clear) }

    private fun receive(event: Event) {
        when (event) {
            is Event.OfSession -> {
                val old = session.phase
                session = event.session
                // Alerts of an account that is logged out are nobody's business.
                if (old == Session.Phase.CONNECTED && session.phase == Session.Phase.LOGIN) alerts.clearAll()
                updateStay()
                screen?.changed(Part.SESSION)
                if (old != session.phase) openWanted()
            }
            is Event.OfSidebar -> { sidebar = event.sidebar; screen?.changed(Part.SIDEBAR); openWanted() }
            is Event.OfConversation -> { conversation = event.conversation; clearAlert(); screen?.changed(Part.CONVERSATION) }
            is Event.OfMembers -> { members = event.members; screen?.changed(Part.MEMBERS) }
            is Event.OfFind -> { find = event.find; screen?.changed(Part.FIND) }
            is Event.OfTranscript -> if (transcript.apply(event.update)) screen?.transcriptChanged() else send("resync")
            is Event.OfComposer -> if (draft.apply(event.update)) screen?.composerChanged()
            is Event.Scroll -> screen?.scrollTo(event.target)
                // Answered in any case: the engine ignores scrolling until then.
                ?: event.target.token?.let { send("found", "token" to it, "bottom" to false) }
            is Event.Copy -> screen?.copy(event.text)
            is Event.OpenUrl -> screen?.openLink(event.url)
            is Event.OfAlert -> alerts.show(event.alert)
            Event.Unreadable -> phone.log(1, "app", "The app may show old information")
            is Event.Stopped -> engineStopped(event.error)
        }
    }

    /** The engine only ends by itself after an internal error. */
    private fun engineStopped(error: String?) {
        val old = engine ?: return
        engine = null
        generation++
        ending = thread(name = "snack-end") { old.shutDown() }
        stopped = error ?: "Snack has stopped."
        session = Session()
        draft.reset()
        updateStay()
        screen?.changed(Part.SESSION)
    }
}
