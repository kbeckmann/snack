package org.snack.snack.panels

import kotlin.math.max
import kotlin.math.min

/**
 * Where the three panels are: conversations on the left, the chat in the
 * middle, people on the right. On a narrow screen the chat covers both and
 * slides aside; wide screens have room to show them beside it. In pixels;
 * [density] is the number of them in a dp.
 */
data class PanelLayout(val width: Float = 0f, val density: Float = 1f, /** Only rooms have a list of people. */ val hasRight: Boolean = false) {
    enum class Place { LEFT, CENTER, RIGHT }

    private fun dp(value: Int) = value * density

    val leftPinned get() = width >= dp(700)
    val rightPinned get() = hasRight && width >= dp(1000)
    val leftWidth get() = if (leftPinned) dp(300) else min(dp(340), max(0f, width - dp(56)))
    val rightWidth get() = if (rightPinned) dp(260) else min(dp(320), max(0f, width - dp(72)))
    val centerStart get() = if (leftPinned) leftWidth else 0f
    val centerWidth get() = max(0f, width - centerStart - if (rightPinned) rightWidth else 0f)

    /** How far the chat has moved when a panel is fully open. */
    fun offset(place: Place) = when (place) {
        Place.LEFT -> if (leftPinned) 0f else leftWidth
        Place.CENTER -> 0f
        Place.RIGHT -> if (hasRight && !rightPinned) -rightWidth else 0f
    }

    /** The nearest place this layout has: pinned panels are always open. */
    fun valid(place: Place) = if (offset(place) == 0f) Place.CENTER else place

    /** The offset while dragging from [place]. A drag goes one place at most,
     * so closing one panel does not open the other. */
    fun drag(place: Place, distance: Float): Float {
        val low = if (place == Place.LEFT) 0f else offset(Place.RIGHT)
        val high = if (place == Place.RIGHT) 0f else offset(Place.LEFT)
        return (offset(place) + distance).coerceIn(low, high)
    }

    fun canDrag(place: Place, distance: Float) = drag(place, distance) != offset(place)

    /** Where a drag that ends at [offset] with [velocity] (pixels a second) comes to rest. */
    fun rest(place: Place, offset: Float, velocity: Float): Place {
        val target = drag(place, offset + velocity * 0.15f - offset(place))
        if (target > 0 && target > offset(Place.LEFT) / 2) return Place.LEFT
        if (target < 0 && target < offset(Place.RIGHT) / 2) return Place.RIGHT
        return Place.CENTER
    }

    /** The panels below follow the chat a little, for depth. */
    fun leftShift(moved: Float) = if (leftPinned) 0f else (max(0f, moved) - offset(Place.LEFT)) * 0.2f
    fun rightShift(moved: Float) = if (rightPinned || !hasRight) 0f else (min(0f, moved) - offset(Place.RIGHT)) * 0.2f
}
