package org.snack.snack.chat

import android.animation.ValueAnimator
import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.os.Build
import android.os.Bundle
import android.util.LruCache
import android.view.InputDevice
import android.view.MotionEvent
import android.view.VelocityTracker
import android.view.ViewConfiguration
import android.view.ViewGroup
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction
import android.widget.EdgeEffect
import android.widget.OverScroller
import org.snack.snack.engine.Row
import org.snack.snack.images.ImageStore
import org.snack.snack.ui.Palette
import org.snack.snack.ui.closeKeyboard
import org.snack.snack.ui.dp
import org.snack.snack.ui.rounded
import kotlin.math.abs
import kotlin.math.roundToInt

/**
 * The messages. It follows the newest one while that is on screen, and keeps
 * what is being read in place otherwise.
 *
 * Only the rows on screen have views. Rows are measured shortly before they
 * come into view; the heights of the others are estimated. When a height turns
 * out different, or rows come and go, the text on screen stays where it is.
 */
class TranscriptView(context: Context, private val store: ImageStore, private val actions: MessageActions) : ViewGroup(context) {
    var onScroll: (bottom: Boolean, top: Boolean) -> Unit = { _, _ -> }
    /** Whether there is something below what is on screen. */
    var onAway: (Boolean) -> Unit = {}

    private var rows = emptyList<Row>()
    private var places = emptyMap<String, Int>()
    private var heights = IntArray(0)
    /** Whether a height was measured, not estimated. */
    private var exact = BooleanArray(0)
    private var positions = RowPositions()
    private var metrics: Metrics? = null
    /** Laid out texts, for the rows around the screen only. */
    private val layouts = LruCache<String, RowLayout>(150)
    private val shown = HashMap<String, RowView>()
    private val spare = ArrayList<RowView>()

    private var offset = 0
    private var follows = true
    /** The place to start at, until the size is known. */
    private var start: ScrollAnchor? = null
    private var reported: Pair<Boolean, Boolean>? = null

    private val scroller = OverScroller(context)
    /** Where the scroller was last. It only gives distances, so that rows can change while it runs. */
    private var scrolled = 0
    private var gliding = false
    /** On the way to the end, which can move meanwhile. */
    private var toEnd = false
    private var dragging = false
    private var pointer = -1
    private var downX = 0f
    private var downY = 0f
    private var lastY = 0f
    private var speed: VelocityTracker? = null
    private val configuration = ViewConfiguration.get(context)
    private val topEdge = EdgeEffect(context)
    private val bottomEdge = EdgeEffect(context)

    init {
        setWillNotDraw(false)
        setBackgroundColor(Palette.WINDOW)
        clipChildren = true
        isVerticalScrollBarEnabled = true
        isScrollbarFadingEnabled = true
        verticalScrollbarThumbDrawable = rounded(Palette.BORDER, dp(2).toFloat())
        scrollBarSize = dp(4)
        topEdge.color = Palette.ACCENT
        bottomEdge.color = Palette.ACCENT
    }

    // Content

    /** Shows a conversation from its end. */
    fun reset() {
        stop()
        follows = true
        reported = null
        show(emptyList())
    }

    fun show(new: List<Row>) {
        val anchor = if (sticks) null else anchor()
        val (old, before, oldHeights, oldExact) = State(rows, places, heights, exact)
        rows = new
        places = HashMap<String, Int>(new.size * 2).also { for ((index, row) in new.withIndex()) it.putIfAbsent(row.key, index) }
        heights = IntArray(new.size)
        exact = BooleanArray(new.size)
        val metrics = metrics ?: return
        for ((index, row) in new.withIndex()) {
            val place = before[row.key]
            if (place != null && old[place] == row) { heights[index] = oldHeights[place]; exact[index] = oldExact[place] }
            else heights[index] = metrics.estimate(row)
        }
        positions = RowPositions(heights)
        restore(anchor)
        fill()
        report()
    }

    private data class State(val rows: List<Row>, val places: Map<String, Int>, val heights: IntArray, val exact: BooleanArray)

    private fun layout(row: Row, metrics: Metrics): RowLayout =
        layouts.get(row.key)?.takeIf { it.row == row } ?: RowLayout(row, metrics).also { layouts.put(row.key, it) }

    /** Forgets what was laid out, as dates and times read differently now. */
    fun timesChanged() {
        layouts.evictAll()
        fill()
    }

    /** Forgets all heights, for a new width. */
    private fun measureAgain(anchor: ScrollAnchor?) {
        val metrics = Metrics(context, width).also { metrics = it }
        layouts.evictAll()
        heights = IntArray(rows.size) { metrics.estimate(rows[it]) }
        exact = BooleanArray(rows.size)
        positions = RowPositions(heights)
        restore(anchor)
    }

    // Position

    /** Whether new messages move the text: not below a finger, and not on the way. */
    private val sticks get() = follows && !dragging && !gliding

    private fun anchor(height: Int = this.height) =
        ScrollAnchor.of(positions, offset, height, { rows[it].key }) { rows[it].kind != Row.Kind.MESSAGE }

    /** The place to come back to later, or null at the end. */
    fun place(): ScrollAnchor? = if (follows || rows.isEmpty()) null else anchor()

    fun goTo(anchor: ScrollAnchor) {
        stop()
        follows = false
        if (metrics == null) { start = anchor; return }
        restore(anchor)
        fill()
        report()
    }

    private fun restore(anchor: ScrollAnchor?) {
        offset = when {
            sticks -> positions.end(height)
            else -> anchor?.offset(places, positions, height) ?: positions.clamp(offset, height)
        }
    }

    override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) {
        if (width != oldWidth || metrics == null) {
            measureAgain(if (follows) null else start ?: anchor(oldHeight))
            start = null
        // The keyboard pushes the text up instead of covering it.
        } else offset = if (sticks) positions.end(height) else positions.clamp(offset + oldHeight - height, height)
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        fill()
        report()
    }

    /** Measures the rows on and near the screen, and gives those on it a view. */
    private fun fill() {
        val metrics = metrics ?: return
        if (width == 0 || height == 0) return
        // Each round measures at least one more row, so this ends.
        while (true) {
            val lead = positions.lead(height)
            val near = positions.rows(offset - lead - height / 2, offset - lead + height * 3 / 2).filter { !exact[it] }
            if (near.isEmpty()) break
            val anchor = if (sticks) null else anchor()
            for (index in near) { heights[index] = layout(rows[index], metrics).height; exact[index] = true }
            positions = RowPositions(heights)
            restore(anchor)
        }
        val lead = positions.lead(height)
        val visible = positions.rows(offset - lead, offset - lead + height)
        val leaving = shown.entries.iterator()
        while (leaving.hasNext()) {
            val (key, view) = leaving.next()
            val place = places[key]
            if (place != null && place in visible) continue
            leaving.remove()
            view.clear()
            view.visibility = INVISIBLE
            spare.add(view)
        }
        for (index in visible) {
            val row = rows[index]
            // A key that is there twice shows its first row.
            if (places[row.key] != index) continue
            val view = shown.getOrPut(row.key) { take() }
            view.show(layout(row, metrics), metrics)
            val (top, high) = Pair(positions.top(index) + lead - offset, heights[index])
            if (view.width != width || view.height != high || view.isLayoutRequested) {
                view.measure(MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(high, MeasureSpec.EXACTLY))
                view.layout(0, top, width, top + high)
            } else view.offsetTopAndBottom(top - view.top)
        }
    }

    /** Views are never removed, as that would lay out the whole screen again. */
    private fun take(): RowView {
        spare.removeLastOrNull()?.let { it.visibility = VISIBLE; return it }
        return RowView(context, store, actions).also { addViewInLayout(it, -1, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT), true) }
    }

    /** Moves by some pixels and returns how many it was. */
    private fun moveBy(distance: Int): Int {
        val before = offset
        offset = positions.clamp(offset + distance, height)
        val moved = offset - before
        if (moved != 0) {
            fill()
            awakenScrollBars()
            sendAccessibilityEvent(AccessibilityEvent.TYPE_VIEW_SCROLLED)
        }
        return moved
    }

    /** The user moved it. */
    private fun scroll(distance: Int): Int {
        val moved = moveBy(distance)
        follows = atEnd
        report()
        return moved
    }

    fun page(down: Boolean) { stop(); scroll(if (down) height * 4 / 5 else -height * 4 / 5) }

    fun scrollToEnd(animated: Boolean) {
        stop()
        follows = true
        val distance = positions.end(height) - offset
        // A long way is not worth watching.
        if (animated && distance in 1..height * 4 && ValueAnimator.areAnimatorsEnabled()) {
            gliding = true
            toEnd = true
            scrolled = 0
            scroller.startScroll(0, 0, 0, distance, 300)
            postInvalidateOnAnimation()
        } else {
            offset = positions.end(height)
            fill()
        }
        report()
    }

    /** Shows a row in the middle. Returns whether that is also the end, or null
     * if there is no such row. */
    fun scrollTo(key: String): Boolean? {
        val index = places[key] ?: return null
        val metrics = metrics ?: return null
        if (index >= positions.count || height == 0) return null
        stop()
        follows = false
        heights[index] = layout(rows[index], metrics).height
        exact[index] = true
        positions = RowPositions(heights)
        // The rows around it are measured on the way, which can move it.
        repeat(3) {
            offset = positions.clamp((positions.top(index) + positions.bottom(index) - height) / 2, height)
            fill()
        }
        follows = atEnd
        onAway(!atEnd)
        // The engine learns it when it listens again.
        reported = null
        return atEnd
    }

    private val atEnd get() = offset >= positions.end(height) - dp(24)
    /** Early enough to load more before the end is reached. */
    private val atStart get() = offset < height * 3 / 2

    private fun report() {
        if (metrics == null || height == 0 || rows.isEmpty()) return onAway(false)
        onAway(!atEnd)
        val now = Pair(atEnd, atStart)
        if (now == reported) return
        reported = now
        onScroll(now.first, now.second)
    }

    /** Asks for older messages again after some arrived: while they are missing
     * the start stays interesting. */
    fun reportAgain() {
        if (reported?.second == true) reported = null
        report()
    }

    // Touches. Rows see them first; one that goes up or down is taken over.

    private fun stop() {
        scroller.forceFinished(true)
        gliding = false
        toEnd = false
    }

    override fun computeScroll() {
        if (!gliding) return
        val goes = scroller.computeScrollOffset()
        val now = scroller.currY
        val wanted = now - scrolled
        scrolled = now
        val moved = moveBy(wanted)
        if (!toEnd) follows = atEnd
        val blocked = wanted != 0 && moved == 0
        if (goes && !blocked) postInvalidateOnAnimation()
        else if (toEnd) { stop(); offset = positions.end(height); fill() }
        else {
            if (goes) absorb(wanted)
            stop()
            rest()
        }
        report()
    }

    /** Goes the last bit to the end, if it is that near. */
    private fun rest() { if (sticks && offset != positions.end(height)) scrollToEnd(true) }

    private fun absorb(direction: Int) {
        (if (direction < 0) topEdge else bottomEdge).onAbsorb(scroller.currVelocity.toInt())
        postInvalidateOnAnimation()
    }

    private fun down(event: MotionEvent) {
        pointer = event.getPointerId(0)
        downX = event.x
        downY = event.y
        lastY = event.y
        speed?.recycle()
        speed = VelocityTracker.obtain().apply { addMovement(event) }
        // A touch stops it, and is not a tap then.
        dragging = gliding && !scroller.isFinished
        if (dragging) parent.requestDisallowInterceptTouchEvent(true)
        stop()
    }

    /** Whether the finger went far enough up or down. */
    private fun decide(event: MotionEvent) {
        val index = event.findPointerIndex(pointer)
        if (dragging || index < 0) return
        val y = event.getY(index) - downY
        if (abs(y) <= configuration.scaledTouchSlop || abs(y) < abs(event.getX(index) - downX)) return
        dragging = true
        lastY = event.getY(index)
        parent.requestDisallowInterceptTouchEvent(true)
    }

    private fun up() {
        dragging = false
        pointer = -1
        speed?.recycle()
        speed = null
        topEdge.onRelease()
        bottomEdge.onRelease()
        if (!topEdge.isFinished || !bottomEdge.isFinished) postInvalidateOnAnimation()
        rest()
    }

    override fun onInterceptTouchEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> down(event)
            MotionEvent.ACTION_MOVE -> { speed?.addMovement(event); decide(event) }
            MotionEvent.ACTION_POINTER_UP -> changePointer(event)
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> up()
        }
        return dragging
    }

    @SuppressLint("ClickableViewAccessibility") // Nothing here is clicked.
    override fun onTouchEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> if (pointer < 0) down(event)
            MotionEvent.ACTION_POINTER_DOWN -> {
                pointer = event.getPointerId(event.actionIndex)
                lastY = event.getY(event.actionIndex)
            }
            MotionEvent.ACTION_POINTER_UP -> changePointer(event)
            MotionEvent.ACTION_MOVE -> {
                speed?.addMovement(event)
                decide(event)
                val index = event.findPointerIndex(pointer)
                if (!dragging || index < 0) return true
                val y = event.getY(index)
                val wanted = (lastY - y).roundToInt()
                if (wanted == 0) return true
                lastY = y
                val across = event.getX(index) / width
                val left = relax(wanted, across)
                pull(left - scroll(left), across)
            }
            MotionEvent.ACTION_UP -> {
                if (!dragging) closeKeyboard()
                speed?.computeCurrentVelocity(1000, configuration.scaledMaximumFlingVelocity.toFloat())
                val velocity = -(speed?.getYVelocity(pointer) ?: 0f).toInt()
                val flings = dragging && abs(velocity) > configuration.scaledMinimumFlingVelocity
                if (flings) {
                    gliding = true
                    scrolled = 0
                    scroller.fling(0, 0, 0, velocity, 0, 0, -FAR, FAR)
                    postInvalidateOnAnimation()
                }
                up()
            }
            MotionEvent.ACTION_CANCEL -> up()
        }
        return true
    }

    private fun changePointer(event: MotionEvent) {
        if (event.getPointerId(event.actionIndex) != pointer) return
        val other = if (event.actionIndex == 0) 1 else 0
        pointer = event.getPointerId(other)
        lastY = event.getY(other)
        downX = event.getX(other)
        downY = event.getY(other)
    }

    /** A stretched edge goes back first. Returns what is left to scroll. */
    private fun relax(wanted: Int, across: Float): Int {
        if (Build.VERSION.SDK_INT < 31 || height == 0) return wanted
        val part = -abs(wanted).toFloat() / height
        val used = when {
            wanted > 0 && topEdge.distance > 0 -> topEdge.onPullDistance(part, across)
            wanted < 0 && bottomEdge.distance > 0 -> bottomEdge.onPullDistance(part, 1 - across)
            else -> return wanted
        }
        postInvalidateOnAnimation()
        val pixels = (abs(used) * height).roundToInt()
        return if (wanted > 0) maxOf(0, wanted - pixels) else minOf(0, wanted + pixels)
    }

    private fun pull(rest: Int, across: Float) {
        if (rest == 0 || height == 0) return
        val part = abs(rest).toFloat() / height
        if (rest < 0) topEdge.onPull(part, across) else bottomEdge.onPull(part, 1 - across)
        postInvalidateOnAnimation()
    }

    override fun draw(canvas: Canvas) {
        super.draw(canvas)
        var again = false
        if (!topEdge.isFinished) {
            topEdge.setSize(width, height)
            again = topEdge.draw(canvas)
        }
        if (!bottomEdge.isFinished) {
            canvas.save()
            canvas.rotate(180f, width / 2f, height / 2f)
            bottomEdge.setSize(width, height)
            again = bottomEdge.draw(canvas) || again
            canvas.restore()
        }
        if (again) postInvalidateOnAnimation()
    }

    override fun onGenericMotionEvent(event: MotionEvent): Boolean {
        if (event.isFromSource(InputDevice.SOURCE_CLASS_POINTER) && event.actionMasked == MotionEvent.ACTION_SCROLL) {
            val turn = event.getAxisValue(MotionEvent.AXIS_VSCROLL)
            stop()
            if (turn != 0f) { scroll((-turn * configuration.scaledVerticalScrollFactor).roundToInt()); return true }
        }
        return super.onGenericMotionEvent(event)
    }

    override fun onDetachedFromWindow() {
        super.onDetachedFromWindow()
        stop()
        up()
    }

    override fun computeVerticalScrollRange() = maxOf(positions.total, height)
    override fun computeVerticalScrollOffset() = offset
    override fun computeVerticalScrollExtent() = height

    // TalkBack

    override fun getAccessibilityClassName(): CharSequence = "android.widget.ScrollView"

    override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
        super.onInitializeAccessibilityNodeInfo(info)
        info.isScrollable = positions.total > height
        if (offset > 0) { info.addAction(AccessibilityAction.ACTION_SCROLL_BACKWARD); info.addAction(AccessibilityAction.ACTION_SCROLL_UP) }
        if (offset < positions.end(height)) { info.addAction(AccessibilityAction.ACTION_SCROLL_FORWARD); info.addAction(AccessibilityAction.ACTION_SCROLL_DOWN) }
    }

    override fun performAccessibilityAction(action: Int, arguments: Bundle?): Boolean {
        val down = action == AccessibilityNodeInfo.ACTION_SCROLL_FORWARD || action == AccessibilityAction.ACTION_SCROLL_DOWN.id
        val up = action == AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD || action == AccessibilityAction.ACTION_SCROLL_UP.id
        if (!down && !up) return super.performAccessibilityAction(action, arguments)
        stop()
        return scroll(if (down) height * 4 / 5 else -height * 4 / 5) != 0
    }

    override fun onInitializeAccessibilityEvent(event: AccessibilityEvent) {
        super.onInitializeAccessibilityEvent(event)
        event.isScrollable = positions.total > height
        event.scrollY = offset
        event.maxScrollY = positions.end(height)
    }

    override fun shouldDelayChildPressedState() = true

    private companion object { const val FAR = 10_000_000 }
}
