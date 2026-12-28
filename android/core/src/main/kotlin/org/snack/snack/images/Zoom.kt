package org.snack.snack.images

import kotlin.math.max
import kotlin.math.min

/** An image on the screen: [scale] 1 fits it in, [x] and [y] are its upper left corner. */
class Zoom {
    var scale = 1f; private set
    var x = 0f; private set
    var y = 0f; private set
    var maximum = 3f; private set
    /** The size at scale 1. */
    var width = 0f; private set
    var height = 0f; private set
    private var spaceWidth = 0f
    private var spaceHeight = 0f

    /** Fits an image into a space, all of it in view. */
    fun fit(imageWidth: Int, imageHeight: Int, width: Int, height: Int) {
        spaceWidth = width.toFloat()
        spaceHeight = height.toFloat()
        val (w, h) = Pair(max(1, imageWidth).toFloat(), max(1, imageHeight).toFloat())
        val fitted = min(spaceWidth / w, spaceHeight / h)
        this.width = w * fitted
        this.height = h * fitted
        // To twice the image's own pixels, and at least three times.
        maximum = if (fitted > 0) max(3f, 2 / fitted) else 3f
        scale = 1f
        x = 0f
        y = 0f
        settle()
    }

    /** Whether the whole image is in view. */
    val isFitted get() = scale <= 1.01f

    /** Scales so that the image's point below [atX], [atY] stays there. */
    fun scaleTo(wanted: Float, atX: Float, atY: Float) {
        val new = wanted.coerceIn(1f, maximum)
        x = atX - (atX - x) * new / scale
        y = atY - (atY - y) * new / scale
        scale = new
        settle()
    }

    fun move(byX: Float, byY: Float) {
        x += byX
        y += byY
        settle()
    }

    fun moveTo(toX: Float, toY: Float) = move(toX - x, toY - y)

    /** Where the corner may be: no edge leaves the screen's, and what is smaller is centered. */
    val rangeX get() = range(width * scale, spaceWidth)
    val rangeY get() = range(height * scale, spaceHeight)

    private fun range(size: Float, space: Float) = if (size <= space) ((space - size) / 2).let { it..it } else (space - size)..0f

    private fun settle() {
        x = x.coerceIn(rangeX)
        y = y.coerceIn(rangeY)
    }
}
