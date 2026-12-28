package org.snack.snack.chat

/**
 * Positions in the transcript. Heights are pixels. Rows that were not on
 * screen yet have an estimated height; `TranscriptView` measures rows before
 * it shows them and keeps the text in its place while it does.
 */
class RowPositions(heights: IntArray = IntArray(0)) {
    private val tops = IntArray(heights.size + 1).also { for (row in heights.indices) it[row + 1] = it[row] + heights[row] }
    val count get() = tops.size - 1
    /** The height of all rows. */
    val total get() = tops[count]

    fun top(row: Int) = tops[row]
    fun bottom(row: Int) = tops[row + 1]

    /** The row at [y], or the nearest one; -1 without rows. */
    fun row(y: Int): Int {
        if (count == 0) return -1
        var (low, high) = Pair(0, count - 1)
        while (low < high) {
            val middle = (low + high + 1) / 2
            if (tops[middle] <= y) low = middle else high = middle - 1
        }
        return low
    }

    /** The rows that touch the range. */
    fun rows(start: Int, end: Int): IntRange = if (count == 0 || end <= 0 || start >= total || end <= start) IntRange.EMPTY else row(start)..row(end - 1)

    /** Space above the first row: a short conversation sits at the bottom. */
    fun lead(height: Int) = (height - total).coerceAtLeast(0)

    /** The scroll offset that shows the end. */
    fun end(height: Int) = (total - height).coerceAtLeast(0)

    fun clamp(offset: Int, height: Int) = offset.coerceIn(0, end(height))
}

/** Rows on screen and where they were, to find the same place again. */
class ScrollAnchor private constructor(
    /** Best first, with how far their lower edges are from the screen's top.
     * The upper edge moves when a message gets or loses its name, or an image
     * above the text on screen appears. */
    private val rows: List<Pair<String, Int>>,
) {
    /** The offset that puts the first surviving row back in its place, or null. */
    fun offset(places: Map<String, Int>, positions: RowPositions, height: Int): Int? {
        for ((key, distance) in rows) {
            val row = places[key] ?: continue
            if (row < positions.count) return positions.clamp(positions.bottom(row) + positions.lead(height) - distance, height)
        }
        return null
    }

    companion object {
        /** [loose] rows are used last. A day or the loading mark keeps its key
         * but not its place when older messages arrive below it. */
        fun of(positions: RowPositions, offset: Int, height: Int, key: (Int) -> String, loose: (Int) -> Boolean = { false }): ScrollAnchor {
            val lead = positions.lead(height)
            val (last, first) = positions.rows(offset - lead, offset - lead + height).partition(loose)
            return ScrollAnchor((first + last).map { key(it) to positions.bottom(it) + lead - offset })
        }
    }
}
