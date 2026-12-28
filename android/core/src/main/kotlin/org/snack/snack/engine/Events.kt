package org.snack.snack.engine

// What the engine sends; see docs/mobile.md. Fields it adds later are ignored.

data class EngineButton(val title: String, val action: Any?)

private fun buttons(fields: Fields) = fields.objects("buttons") { EngineButton(it.text("title"), it.any("action")) }

data class Notice(val id: String, val text: String, val danger: Boolean, val buttons: List<EngineButton>)

/** The one of these names that was sent. */
private inline fun <reified T : Enum<T>> Fields.name(field: String): T {
    val wanted = text(field)
    return enumValues<T>().firstOrNull { it.name.equals(wanted, ignoreCase = true) } ?: throw JsonException("Unknown $field")
}

data class Session(
    val phase: Phase = Phase.CONNECTING,
    val jid: String = "",
    val name: String = "",
    val initials: String = "",
    val color: Int = 0,
    val reconnecting: Boolean = false,
    val login: Login = Login(),
    val join: Join = Join(),
    val notices: List<Notice> = emptyList(),
) {
    enum class Phase { LOGIN, CONNECTING, CONNECTED, CLOSING }

    data class Login(
        val jid: String = "",
        val remember: Boolean = true,
        /** The settings could not be read, so nothing may replace them yet. */
        val blocked: Boolean = false,
        val unlocking: Boolean = false,
        val saved: Boolean = false,
        val error: String? = null,
        /** The server refused the password. */
        val retype: Boolean = false,
        val messages: List<String> = emptyList(),
        val buttons: List<EngineButton> = emptyList(),
    )

    data class Join(val joining: Boolean = false, val error: String? = null)

    companion object {
        fun read(fields: Fields): Session {
            val login = fields.fields("login")
            val join = fields.fields("join")
            return Session(
                fields.name("phase"), fields.text("jid"), fields.text("name"), fields.text("initials"), fields.int("color"), fields.flag("reconnecting"),
                Login(login.text("jid"), login.flag("remember"), login.flag("blocked"), login.flag("unlocking"), login.flag("saved"),
                    login.textOrNull("error"), login.flag("retype"), login.texts("messages"), buttons(login)),
                Join(join.flag("joining"), join.textOrNull("error")),
                fields.objects("notices") { Notice(it.text("id"), it.text("text"), it.flag("danger"), buttons(it)) },
            )
        }
    }
}

data class Sidebar(val server: String = "", val groups: List<Group> = emptyList(), val unread: Int = 0) {
    data class Row(
        val jid: String, val title: String, val kind: Kind, val unread: Boolean, val active: Boolean, val initials: String, val color: Int,
        val detail: String?, val failed: Boolean, val time: Long?,
    ) {
        enum class Kind { ROOM, CHAT, PENDING, EARLIER }
    }

    data class Group(val id: String, val title: String, val kind: Kind, val rows: List<Row>) {
        enum class Kind { ROOMS, CHATS, EARLIER }
    }

    companion object {
        fun read(fields: Fields) = Sidebar(fields.text("server"), fields.objects("groups") { group ->
            Group(group.text("id"), group.text("title"), group.name("kind"), group.objects("rows") {
                Row(it.text("jid"), it.text("title"), it.name("kind"), it.flag("unread"), it.flag("active"), it.text("initials"), it.int("color"),
                    it.textOrNull("detail"), it.flagOrNull("failed") ?: false, it.longOrNull("time"))
            })
        }, fields.int("unread"))
    }
}

data class Conversation(
    /** Counts opened conversations. Actions about one carry it. */
    val view: Long = 0,
    val kind: Kind = Kind.NONE,
    val jid: String? = null,
    val title: String = "",
    val detail: String = "",
    val notices: List<String> = emptyList(),
    val placeholder: String? = null,
    val members: Int = 0,
) {
    enum class Kind { NONE, ROOM, CHAT }

    companion object {
        fun read(fields: Fields) = Conversation(fields.long("view"), fields.name("kind"), fields.textOrNull("jid"), fields.text("title"), fields.text("detail"),
            if (fields.has("notices")) fields.texts("notices") else emptyList(), fields.textOrNull("placeholder"), fields.intOrNull("members") ?: 0)
    }
}

data class Members(val view: Long = 0, val members: List<Member> = emptyList()) {
    data class Member(val name: String, val initials: String, val color: Int, val presence: Presence, val detail: String?, val me: Boolean, val jid: String?)

    enum class Presence { ONLINE, AWAY, BUSY }

    companion object {
        fun read(fields: Fields) = Members(fields.long("view"), fields.objects("members") {
            Member(it.text("name"), it.text("initials"), it.int("color"), it.name("presence"), it.textOrNull("detail"), it.flag("me"), it.textOrNull("jid"))
        })
    }
}

data class ComposerUpdate(val view: Long, val seq: Long, val text: String, val cursor: Int) {
    companion object {
        fun read(fields: Fields) = ComposerUpdate(fields.long("view"), fields.long("seq"), fields.text("text"), fields.int("cursor"))
    }
}

data class Find(val open: Boolean = false, val query: String = "", val all: Boolean = false, val result: String = "", val count: Int = 0, val error: String? = null) {
    companion object {
        fun read(fields: Fields) = Find(fields.flag("open"), fields.textOrNull("query") ?: "", fields.flagOrNull("all") ?: false,
            fields.textOrNull("result") ?: "", fields.intOrNull("count") ?: 0, fields.textOrNull("error"))
    }
}

data class Alert(val conversation: String, val title: String, val body: String)

data class ScrollTarget(val view: Long, val row: String?, val token: String?)

/** One line of the transcript. */
data class Row(
    val key: String,
    val kind: Kind,
    val time: Long = 0,
    val text: String = "",
    // The rest is for messages.
    val message: Long = 0,
    val head: Boolean = false,
    val from: String = "",
    val service: Boolean = false,
    val me: Boolean = false,
    val initials: String = "",
    val color: Int = 0,
    val links: List<Span> = emptyList(),
    val mentions: List<Span> = emptyList(),
    val images: List<Image> = emptyList(),
    val mention: Boolean = false,
    val badge: String? = null,
    val failed: Boolean = false,
    /** 0, or 1 for a search result and 2 for the current one. */
    val hit: Int = 0,
) {
    enum class Kind { MESSAGE, EVENT, DAY, OLDER, NEW, HISTORY }

    data class Span(val start: Int, val end: Int)

    data class Image(val url: String, val path: String, val width: Int, val height: Int)

    fun link(span: Span) = text.substring(span.start, span.end)

    /** Whether the message is nothing but a link whose image is shown. */
    val isOnlyImage get() = images.size == 1 && images[0].url == text.trim()

    companion object {
        fun read(fields: Fields): Row {
            val (key, kind) = Pair(fields.text("k"), fields.name<Kind>("t"))
            if (kind != Kind.MESSAGE) return Row(key, kind, fields.longOrNull("time") ?: 0, fields.textOrNull("text") ?: "")
            val body = fields.text("body")
            return Row(
                key, kind, fields.long("time"), body, fields.long("id"), fields.flag("head"), fields.text("from"), fields.flag("service"), fields.flag("me"),
                fields.text("initials"), fields.int("color"), spans(fields.list("links"), body.length), spans(fields.list("mentions"), body.length),
                fields.objects("images") { Image(it.text("url"), it.text("path"), it.int("width"), it.int("height")) },
                fields.flag("mention"), fields.textOrNull("badge"), fields.flag("failed"), fields.int("hit"),
            )
        }

        /** Marks outside the text would crash, so only sound ones pass. */
        private fun spans(pairs: List<*>, length: Int): List<Span> = pairs.mapNotNull { pair ->
            val numbers = pair as? List<*> ?: return@mapNotNull null
            val (start, count) = Pair(numbers.getOrNull(0) as? Long, numbers.getOrNull(1) as? Long)
            if (start == null || count == null || numbers.size != 2 || start < 0 || count <= 0 || start > length || count > length - start) null
            else Span(start.toInt(), (start + count).toInt())
        }
    }
}

/** The transcript as changes to the one before. */
class TranscriptUpdate(
    val view: Long,
    /** The revision this changes; 0 starts from nothing. */
    val base: Long,
    val revision: Long,
    val count: Int,
    val segments: List<Segment>,
) {
    sealed interface Segment {
        class Copy(val start: Long, val count: Long) : Segment
        class Rows(val rows: List<Row>) : Segment
    }

    companion object {
        fun read(fields: Fields) = TranscriptUpdate(fields.long("view"), fields.long("base"), fields.long("revision"), fields.int("count"),
            fields.list("segments").map { segment ->
                if (segment is List<*>) {
                    val (start, count) = Pair(segment.getOrNull(0) as? Long, segment.getOrNull(1) as? Long)
                    if (start == null || count == null) throw JsonException("A bad segment")
                    Segment.Copy(start, count)
                } else Segment.Rows(Fields.of(segment).objects("rows", Row::read))
            })
    }
}

/** The transcript the app has. */
class Transcript {
    var view = 0L; private set
    var revision = 0L; private set
    var rows: List<Row> = emptyList(); private set

    /** False if the update does not fit; then everything must be sent again. */
    fun apply(update: TranscriptUpdate): Boolean {
        if (update.base != 0L && (update.base != revision || update.view != view)) return false
        val old = if (update.base == 0L) emptyList() else rows
        val new = ArrayList<Row>(update.count.coerceIn(0, 10_000))
        for (segment in update.segments) when (segment) {
            is TranscriptUpdate.Segment.Copy -> {
                if (segment.start < 0 || segment.count < 0 || segment.start > old.size || segment.count > old.size - segment.start) return false
                new.addAll(old.subList(segment.start.toInt(), (segment.start + segment.count).toInt()))
            }
            is TranscriptUpdate.Segment.Rows -> new.addAll(segment.rows)
        }
        if (new.size != update.count) return false
        view = update.view
        revision = update.revision
        rows = new
        return true
    }
}
