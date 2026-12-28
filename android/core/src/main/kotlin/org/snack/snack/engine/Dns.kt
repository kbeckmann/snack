package org.snack.snack.engine

/** Reads the answer to an SRV question (RFC 1035 and 2782). */
object Dns {
    private const val SRV = 33

    /**
     * The records, none if the server says there are none, or null if it did
     * not answer the question. Names keep their final dot; "." alone means
     * that the service is not offered.
     */
    fun srv(message: ByteArray): List<Services.Record>? = try { Reader(message).read() } catch (_: IndexOutOfBoundsException) { null }

    private class Reader(private val bytes: ByteArray) {
        private var at = 0

        private fun byte() = bytes[at++].toInt() and 255
        private fun number() = byte() shl 8 or byte()

        fun read(): List<Services.Record>? {
            at = 2
            val flags = number()
            // An answer, and all of it.
            if (flags and 0x8000 == 0 || flags and 0x0200 != 0) return null
            when (flags and 15) { 0 -> {} 3 -> return emptyList(); else -> return null }
            val (questions, answers) = Pair(number(), number())
            at = 12
            repeat(questions) { name() ?: return null; at += 4 }
            val records = ArrayList<Services.Record>()
            repeat(answers) {
                name() ?: return null
                val (type, kind) = Pair(number(), number())
                at += 4
                val end = number().let { it + at }
                if (end > bytes.size) return null
                // An alias on the way to the records has another type.
                if (type == SRV && kind == 1) {
                    val (priority, weight, port) = Triple(number(), number(), number())
                    val host = name() ?: return null
                    if (at != end) return null
                    records.add(Services.Record(host, port, priority, weight))
                }
                at = end
            }
            return records
        }

        /** Null if a name is not sound, for example goes round in circles. */
        private fun name(): String? {
            val name = StringBuilder()
            var after = -1
            var jumps = 0
            while (true) {
                val length = byte()
                when {
                    length == 0 -> { if (after >= 0) at = after; return if (name.isEmpty()) "." else name.toString() }
                    length >= 0xC0 -> {
                        val target = length and 63 shl 8 or byte()
                        if (after < 0) after = at
                        if (++jumps > 32) return null
                        at = target
                    }
                    length > 63 || at + length > bytes.size || name.length + length > 254 -> return null
                    else -> {
                        val label = String(bytes, at, length, Charsets.UTF_8)
                        // A dot or a control character inside a label would make another name.
                        if (label.any { it == '.' || it <= ' ' }) return null
                        name.append(label).append('.')
                        at += length
                    }
                }
            }
        }
    }
}
