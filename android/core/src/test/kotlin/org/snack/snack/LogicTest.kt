// Tests for the parts of the app that need no phone, with the real engine, in
// a new folder and without a login. Run by android/test.sh.
@file:Suppress("PLATFORM_CLASS_MAPPED_TO_KOTLIN")

package org.snack.snack

import org.snack.snack.chat.DraftState
import org.snack.snack.chat.RowPositions
import org.snack.snack.chat.ScrollAnchor
import org.snack.snack.engine.*
import org.snack.snack.images.Zoom
import org.snack.snack.panels.PanelLayout
import org.snack.snack.panels.PanelLayout.Place.*
import java.io.File
import java.util.concurrent.ConcurrentLinkedQueue
import kotlin.concurrent.thread
import kotlin.system.exitProcess

private var failures = 0

private fun check(ok: Boolean, name: String) {
    if (!ok) { failures++; println("failed: $name (line ${Throwable().stackTrace.first { "check" !in it.methodName }.lineNumber})") }
}

private inline fun <reified T : Throwable> throws(work: () -> Unit) = try { work(); false } catch (error: Throwable) { error is T }

private fun panels() {
    val phone = PanelLayout(390f, 1f, true)
    check(phone.offset(LEFT) == 334f && phone.offset(RIGHT) == -318f, "a strip of the chat stays visible")
    check(phone.centerStart == 0f && phone.centerWidth == 390f, "the chat covers the screen")
    check(phone.leftShift(334f) == 0f && phone.rightShift(-318f) == 0f && phone.leftShift(0f) < 0 && phone.rightShift(0f) > 0, "open panels sit at the edges")
    check(phone.drag(LEFT, -900f) == 0f && phone.drag(RIGHT, 900f) == 0f, "one drag closes one panel, and opens no other")
    check(!phone.canDrag(LEFT, 1f) && phone.canDrag(LEFT, -1f), "an open panel only closes")
    check(phone.rest(CENTER, 30f, 1500f) == LEFT, "a flick opens")
    check(phone.rest(CENTER, 100f, 0f) == CENTER && phone.rest(CENTER, 200f, 0f) == LEFT, "a slow drag goes to the nearest place")
    check(phone.rest(LEFT, 300f, -4000f) == CENTER, "a hard flick stops at the chat")
    check(phone.rest(CENTER, -30f, -1500f) == RIGHT, "the right panel opens too")
    check(PanelLayout(1170f, 3f, true).offset(LEFT) == 1002f, "the same on a sharp screen")
    val chat = PanelLayout(390f, 1f, false)
    check(!chat.canDrag(CENTER, -1f) && chat.valid(RIGHT) == CENTER, "a direct chat has no right panel")
    val tablet = PanelLayout(820f, 1f, true)
    check(tablet.valid(LEFT) == CENTER && tablet.valid(RIGHT) == RIGHT && !tablet.canDrag(CENTER, 1f), "a tablet pins the list")
    check(tablet.centerStart == 300f && tablet.centerWidth == 520f, "the chat is beside the list")
    val wide = PanelLayout(1194f, 1f, true)
    check(wide.valid(RIGHT) == CENTER && wide.centerStart + wide.centerWidth + wide.rightWidth == 1194f, "a wide screen shows all three")
}

private fun scrolling() {
    val rows = RowPositions(intArrayOf(10, 20, 30, 40))
    check(rows.total == 100 && rows.row(0) == 0 && rows.row(10) == 1 && rows.row(29) == 1 && rows.row(500) == 3, "rows are found by position")
    check(rows.rows(10, 35) == 1..2 && rows.rows(200, 300).isEmpty() && rows.rows(-50, 0).isEmpty() && rows.rows(10, 30) == 1..1, "visible rows")
    check(rows.lead(150) == 50 && rows.end(150) == 0 && rows.end(60) == 40 && rows.clamp(70, 60) == 40, "short lists sit at the bottom")
    check(RowPositions().row(0) == -1 && RowPositions().rows(0, 10).isEmpty(), "an empty list")
    val anchor = ScrollAnchor.of(rows, 15, 30, { "abcd"[it].toString() })
    val grown = RowPositions(intArrayOf(100, 7, 10, 20, 30, 40))
    check(anchor.offset(mapOf("x" to 0, "y" to 1, "a" to 2, "b" to 3, "c" to 4, "d" to 5), grown, 30) == 122, "older rows above move nothing")
    check(anchor.offset(mapOf("c" to 0), RowPositions(intArrayOf(30, 300)), 30) == 0, "a removed row hands over to the next")
    val names = listOf("older", "day", "m1", "m2")
    val top = ScrollAnchor.of(rows, 0, 80, { names[it] }) { it < 2 }
    check(top.offset(mapOf("older" to 0, "day" to 1, "m0" to 2, "m1" to 3, "m2" to 4), RowPositions(intArrayOf(10, 20, 500, 30, 40)), 80) == 500,
        "messages stay in place when older ones arrive below their day")
    check(anchor.offset(emptyMap(), grown, 30) == null, "nothing left to hold on to")
}

private fun zooming() {
    val zoom = Zoom()
    zoom.fit(2000, 1000, 1000, 2000)
    check(zoom.width == 1000f && zoom.height == 500f && zoom.x == 0f && zoom.y == 750f && zoom.isFitted, "all of the image, centered")
    check(zoom.maximum == 4f, "up to twice its own pixels")
    zoom.scaleTo(2f, 500f, 1000f)
    check(zoom.x == -500f && zoom.y == 500f && !zoom.isFitted, "it grows around the fingers")
    zoom.move(9999f, 50f)
    check(zoom.x == 0f && zoom.y == 500f, "no edge comes into the screen")
    zoom.scaleTo(100f, 0f, 0f)
    check(zoom.scale == 4f && zoom.rangeX == -3000f..0f, "not without end")
    zoom.scaleTo(0.1f, 5f, 5f)
    check(zoom.scale == 1f && zoom.x == 0f && zoom.y == 750f, "and back")
    zoom.fit(0, 0, 0, 0)
    check(zoom.maximum >= 3f && !zoom.x.isNaN(), "nothing to show")
}

private fun drafts() {
    val draft = DraftState()
    check(draft.apply(ComposerUpdate(1, 0, "saved", 99)) && draft.text == "saved" && draft.cursor == 5, "the draft of a conversation")
    check(draft.changed("saved!", 6)["seq"] == 1L, "changes are counted")
    draft.changed("saved!!", 7)
    check(!draft.apply(ComposerUpdate(1, 1, "old", 0)) && draft.text == "saved!!", "an old answer is dropped")
    draft.waiting = true
    check(draft.apply(ComposerUpdate(1, 2, "", 0)) && draft.text == "" && !draft.waiting, "the answer to the latest is taken")
    check(draft.apply(ComposerUpdate(2, 0, "other", 0)) && draft.changed("x", 1)["seq"] == 3L, "numbers go on in the next conversation")
}

private fun message(key: String, links: String = "[]") =
    """{"k":"$key","t":"message","id":5,"head":true,"from":"alice","service":false,"me":false,"initials":"A","color":3,"time":1000,"body":"👋 https://example.org","links":$links,"images":[{"url":"https://example.org","path":"/a","width":3,"height":2}],"mention":false,"mentions":[],"badge":null,"failed":false,"hit":0,"later":1}"""

private fun json() {
    val text = """{"a":[1,-2,3.5,true,false,null,"é👋\u00e9\n\"\\\/"],"b":{}}"""
    val value = Json.parse(text)
    check(value == mapOf("a" to listOf(1L, -2L, 3.5, true, false, null, "é👋é\n\"\\/"), "b" to emptyMap<String, Any>()), "every kind of value")
    check(Json.parse(Json.encode(value)) == value, "there and back")
    check(Json.encode(mapOf("a" to "\u0001\uD83D")) == "{\"a\":\"\\u0001\uFFFD\"}", "half a character does not get out")
    for (bad in listOf("", "{", "[1,]", "{\"a\"}", "\"", "\"\\x\"", "\"\\u12\"", "tru", "1 2", "{a:1}", "-", "[".repeat(5000))) {
        check(throws<JsonException> { Json.parse(bad) }, "refused: ${bad.take(9)}")
    }
    val row = Row.read(Fields.parse(message("m5", "[[3,19],[3,99],[-1,2],[4],[22,1],[9223372036854775807,1]]")))
    check(row.links == listOf(Row.Span(3, 22)) && row.link(row.links[0]) == "https://example.org" && row.images[0].width == 3, "only sound ranges pass")
    check(Row.read(Fields.parse("""{"k":"d","t":"day","time":5}""")).kind == Row.Kind.DAY, "a day")
    check(throws<JsonException> { Row.read(Fields.parse("""{"k":"d","t":"what"}""")) }, "an unknown row is refused")
    check(row == Row.read(Fields.parse(message("m5", "[[3,19]]"))), "rows are compared by content")
}

private fun transcripts() {
    fun update(text: String) = TranscriptUpdate.read(Fields.parse(text))
    val transcript = Transcript()
    check(transcript.apply(update("""{"view":1,"base":0,"revision":1,"count":2,"segments":[{"rows":[{"k":"d","t":"day","time":5},${message("a")}]}]}""")), "a first transcript")
    check(transcript.apply(update("""{"view":1,"base":1,"revision":2,"count":3,"segments":[[1,1],{"rows":[${message("b")}]},[0,1]]}""")), "a change")
    check(transcript.rows.map { it.key } == listOf("a", "b", "d"), "copied and new rows")
    for (bad in listOf("""{"view":1,"base":1,"revision":3,"count":0,"segments":[]}""", """{"view":2,"base":2,"revision":3,"count":0,"segments":[]}""",
        """{"view":1,"base":2,"revision":3,"count":4,"segments":[[0,4]]}""", """{"view":1,"base":2,"revision":3,"count":2,"segments":[[0,1]]}""",
        """{"view":1,"base":2,"revision":3,"count":1,"segments":[[-1,1]]}""", """{"view":1,"base":2,"revision":3,"count":1,"segments":[[9223372036854775807,1]]}""")) {
        check(!transcript.apply(update(bad)) && transcript.rows.size == 3, "refused: $bad")
    }
    check(transcript.apply(update("""{"view":2,"base":0,"revision":3,"count":0,"segments":[]}""")) && transcript.rows.isEmpty(), "another conversation")
}

private fun dns() {
    fun name(text: String) = text.split('.').filter { it.isNotEmpty() }.flatMap { listOf(it.length.toByte()) + it.toByteArray().toList() } + 0.toByte()
    fun bytes(vararg values: Int) = values.map { it.toByte() }
    val question = name("_xmpp-client._tcp.example.org") + bytes(0, 33, 0, 1)
    fun answer(type: Int, data: List<Byte>) = bytes(0xC0, 12, 0, type, 0, 1, 0, 0, 1, 0, data.size shr 8, data.size and 255) + data
    fun reply(flags: Int, vararg answers: List<Byte>) = (bytes(1, 2, flags shr 8, flags and 255, 0, 1, 0, answers.size, 0, 0, 0, 0) + question + answers.toList().flatten()).toByteArray()
    // The second name points back at "example.org" in the question.
    val pointer = bytes(0, 5, 0, 10, 0x14, 0x66, 4) + "xmpp".toByteArray().toList() + bytes(0xC0, 12 + 18)
    val good = reply(0x8180, answer(5, name("alias.example.org")), answer(33, pointer), answer(33, bytes(0, 6, 0, 0, 0x14, 0x67) + name("b.example.org")))
    check(Dns.srv(good) == listOf(Services.Record("xmpp.example.org.", 5222, 5, 10), Services.Record("b.example.org.", 5223, 6, 0)), "SRV records")
    check(Dns.srv(reply(0x8180, answer(33, bytes(0, 0, 0, 0, 0, 0, 0)))) == listOf(Services.Record(".", 0, 0, 0)), "no such service")
    check(Dns.srv(reply(0x8183)) == emptyList<Services.Record>() && Dns.srv(reply(0x8180)) == emptyList<Services.Record>(), "no such name")
    check(Dns.srv(reply(0x8182)) == null && Dns.srv(reply(0x0100)) == null && Dns.srv(reply(0x8380)) == null, "no answer")
    check(Dns.srv(reply(0x8180, answer(33, bytes(0, 0, 0, 0, 0, 1, 0xC0, 12 + question.size + 18)))) == null, "a name that goes round in circles")
    for (length in good.indices) check(Dns.srv(good.copyOf(length)) == null, "cut after $length")
    val random = java.util.Random(1)
    repeat(20_000) { Dns.srv(good.copyOf().also { bytes -> repeat(3) { bytes[random.nextInt(bytes.size)] = random.nextInt().toByte() } }) }
}

/** Remembers what the engine says and asks. */
private class Phone : Services {
    val events = ArrayList<Event>()
    val asked = ConcurrentLinkedQueue<String>()

    fun hear(event: Event) { synchronized(events) { events.add(event); (events as Object).notifyAll() } }

    fun wait(name: String, matches: (Event) -> Boolean) {
        val end = System.nanoTime() + 15_000_000_000
        synchronized(events) {
            while (events.none(matches)) {
                val left = (end - System.nanoTime()) / 1_000_000
                if (left <= 0) return check(false, "no event: $name")
                (events as Object).wait(left)
            }
            events.clear()
        }
    }

    fun session(name: String, matches: (Session) -> Boolean) = wait(name) { it is Event.OfSession && matches(it.session) }

    override fun secret(service: String, user: String): Services.Answer { asked.add("get $service $user"); return Services.Answer.Done("saved päss") }
    override fun saveSecret(service: String, user: String, secret: String): Services.Answer { asked.add("save"); return Services.Answer.Done() }
    override fun deleteSecret(service: String, user: String): Services.Answer { asked.add("delete $service $user"); return Services.Answer.NotFound }
    override fun lookup(name: String, done: (List<Services.Record>?) -> Unit) {
        asked.add(name)
        thread { Thread.sleep(50); done(listOf(Services.Record(".", 0, 0, 0))) }
    }
    override fun log(level: Int, target: String, text: String) { if (target == "app") asked.add("log $text") }
}

private fun engine(folder: File) {
    val (data, cache) = Pair(File(folder, "data").apply { mkdirs() }, File(folder, "cache"))
    File(data, "config.toml").writeText("jid = \"me@chat.invalid\"\n")
    val phone = Phone()
    val engine = Engine(data.path, cache.path, phone, phone::hear)
    // A saved login unlocks and looks for its server.
    phone.session("connecting") { it.phase == Session.Phase.CONNECTING }
    for (tries in 0..500) if ("_xmpp-client._tcp.chat.invalid." in phone.asked) break else Thread.sleep(20)
    check("get snack me@chat.invalid" in phone.asked && "_xmpp-client._tcp.chat.invalid." in phone.asked, "the saved login is used")
    engine.send("cancel_login")
    phone.session("back to the login") { it.phase == Session.Phase.LOGIN && it.login.jid == "me@chat.invalid" }
    engine.send("login", "jid" to "me@chat.invalid", "password" to "p\"\\ä👋", "remember" to true)
    phone.session("an error") { it.phase == Session.Phase.LOGIN && it.login.error?.contains("unavailable") == true }
    engine.send("nonsense")
    check(phone.asked.any { it.startsWith("log An action was refused") }, "a refused action is noticed")
    engine.send("forget_login")
    phone.session("forgotten") { !it.login.saved }
    check(phone.asked.any { it.startsWith("delete snack") }, "its password is deleted")
    check(throws<EngineException> { Engine(data.path, cache.path, phone) {} }, "a second engine is refused")
    val busy = List(6) { thread { repeat(2000) { engine.send("covered", "covered" to (it % 2 == 0)) } } }
    // Stopped while others still use it.
    engine.shutDown()
    busy.forEach { it.join() }
    engine.send("resync")
    engine.shutDown()
    phone.wait("a clean end") { it is Event.Stopped && it.error == null }
    check(engine.isGone(), "nothing is left running")
    check(phone.asked.none { "could not be read" in it }, "every event was understood")
    // Stopped at once, several times and from two sides.
    repeat(20) {
        val again = Engine(data.path, cache.path, phone, phone::hear)
        val other = thread { again.shutDown() }
        again.shutDown()
        other.join()
    }
}

fun main(arguments: Array<String>) {
    System.load(arguments[0])
    panels()
    scrolling()
    zooming()
    drafts()
    json()
    transcripts()
    dns()
    engine(File(arguments[1]))
    println(if (failures == 0) "App logic: ok" else "App logic: $failures failed")
    exitProcess(if (failures == 0) 0 else 1)
}
