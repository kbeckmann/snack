package org.snack.snack.engine

/** Text that is not JSON, or not the JSON that was expected. Never quotes it: it can be private. */
class JsonException(message: String) : Exception(message)

/**
 * JSON as plain Kotlin values: null, Boolean, Long, Double, String, List and Map.
 * Android's own org.json does not exist on the computer that runs the tests.
 */
object Json {
    private const val MAX_DEPTH = 64

    fun parse(text: String): Any? = Parser(text).run {
        val value = value(0)
        space()
        if (at != text.length) fail()
        value
    }

    fun encode(value: Any?): String = StringBuilder().also { write(value, it) }.toString()

    private class Parser(private val text: String) {
        var at = 0

        fun fail(): Nothing = throw JsonException("Not JSON at $at")

        fun space() { while (at < text.length && text[at].let { it == ' ' || it == '\n' || it == '\r' || it == '\t' }) at++ }

        private fun take(char: Char): Boolean {
            space()
            if (at < text.length && text[at] == char) { at++; return true }
            return false
        }

        private fun <T> word(word: String, value: T): T { if (!text.startsWith(word, at)) fail(); at += word.length; return value }

        fun value(depth: Int): Any? {
            space()
            if (at >= text.length || depth > MAX_DEPTH) fail()
            return when (text[at]) {
                '{' -> {
                    at++
                    val map = LinkedHashMap<String, Any?>()
                    if (take('}')) return map
                    do {
                        space()
                        val name = string()
                        if (!take(':')) fail()
                        map[name] = value(depth + 1)
                    } while (take(','))
                    if (!take('}')) fail()
                    map
                }
                '[' -> {
                    at++
                    val list = ArrayList<Any?>()
                    if (take(']')) return list
                    do list.add(value(depth + 1)) while (take(','))
                    if (!take(']')) fail()
                    list
                }
                '"' -> string()
                't' -> word("true", true)
                'f' -> word("false", false)
                'n' -> word("null", null)
                else -> number()
            }
        }

        private fun number(): Any {
            val start = at
            while (at < text.length && (text[at] in '0'..'9' || text[at] in "+-.eE")) at++
            val part = text.substring(start, at)
            return part.toLongOrNull() ?: part.toDoubleOrNull()?.takeIf { it.isFinite() } ?: fail()
        }

        private fun string(): String {
            if (at >= text.length || text[at] != '"') fail()
            val start = ++at
            // Most strings have nothing to replace.
            while (at < text.length && text[at] != '"' && text[at] != '\\') at++
            if (at < text.length && text[at] == '"') return text.substring(start, at++)
            val out = StringBuilder(text.length.coerceAtMost(at - start + 32)).append(text, start, at)
            while (true) {
                if (at >= text.length) fail()
                when (val char = text[at++]) {
                    '"' -> return out.toString()
                    '\\' -> {
                        if (at >= text.length) fail()
                        when (val escaped = text[at++]) {
                            '"', '\\', '/' -> out.append(escaped)
                            'n' -> out.append('\n')
                            't' -> out.append('\t')
                            'r' -> out.append('\r')
                            'b' -> out.append('\b')
                            'f' -> out.append('\u000C')
                            'u' -> {
                                if (at + 4 > text.length) fail()
                                var code = 0
                                repeat(4) { code = code * 16 + Character.digit(text[at++], 16).also { if (it < 0) fail() } }
                                out.append(code.toChar())
                            }
                            else -> fail()
                        }
                    }
                    else -> out.append(char)
                }
            }
        }
    }

    private fun write(value: Any?, out: StringBuilder) {
        when (value) {
            null -> out.append("null")
            is Boolean, is Int, is Long -> out.append(value)
            is Double -> if (value.isFinite()) out.append(value) else out.append("null")
            is String -> quote(value, out)
            is List<*> -> {
                out.append('[')
                value.forEachIndexed { index, item -> if (index > 0) out.append(','); write(item, out) }
                out.append(']')
            }
            is Map<*, *> -> {
                out.append('{')
                var first = true
                for ((name, item) in value) {
                    if (first) first = false else out.append(',')
                    quote(name as String, out)
                    out.append(':')
                    write(item, out)
                }
                out.append('}')
            }
            else -> throw IllegalArgumentException("No JSON for this type")
        }
    }

    private fun quote(text: String, out: StringBuilder) {
        out.append('"')
        for ((index, char) in text.withIndex()) {
            when {
                char == '"' || char == '\\' -> out.append('\\').append(char)
                char == '\n' -> out.append("\\n")
                char < ' ' -> out.append("\\u%04x".format(char.code))
                // Half a character cannot be written as UTF-8.
                char.isHighSurrogate() && text.getOrNull(index + 1)?.isLowSurrogate() != true -> out.append('\uFFFD')
                char.isLowSurrogate() && text.getOrNull(index - 1)?.isHighSurrogate() != true -> out.append('\uFFFD')
                else -> out.append(char)
            }
        }
        out.append('"')
    }
}

/** An object from the engine. A field that is missing or of another type is an error. */
@JvmInline
value class Fields(private val map: Map<*, *>) {
    private inline fun <reified T> need(name: String): T = map[name] as? T ?: throw JsonException("No $name")

    fun has(name: String) = map[name] != null
    fun text(name: String): String = need(name)
    fun textOrNull(name: String): String? = if (has(name)) need<String>(name) else null
    fun flag(name: String): Boolean = need(name)
    fun flagOrNull(name: String): Boolean? = if (has(name)) need<Boolean>(name) else null
    fun long(name: String): Long = need(name)
    fun longOrNull(name: String): Long? = if (has(name)) need<Long>(name) else null
    fun int(name: String): Int = long(name).let { if (it in Int.MIN_VALUE..Int.MAX_VALUE) it.toInt() else throw JsonException("$name is too large") }
    fun intOrNull(name: String): Int? = if (has(name)) int(name) else null
    fun any(name: String): Any? = map[name]
    fun fields(name: String): Fields = Fields(need<Map<*, *>>(name))
    fun list(name: String): List<*> = need(name)
    fun texts(name: String): List<String> = list(name).map { it as? String ?: throw JsonException("$name holds no text") }
    inline fun <T> objects(name: String, read: (Fields) -> T): List<T> = list(name).map { read(of(it)) }

    companion object {
        fun of(value: Any?) = Fields(value as? Map<*, *> ?: throw JsonException("Not an object"))
        fun parse(text: String) = of(Json.parse(text))
    }
}
