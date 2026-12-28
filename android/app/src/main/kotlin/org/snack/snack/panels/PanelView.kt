package org.snack.snack.panels

import android.animation.Animator
import android.animation.AnimatorListenerAdapter
import android.animation.ValueAnimator
import android.annotation.SuppressLint
import android.content.Context
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.VelocityTracker
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup
import android.view.animation.DecelerateInterpolator
import org.snack.snack.panels.PanelLayout.Place
import org.snack.snack.ui.Edges
import org.snack.snack.ui.Palette
import org.snack.snack.ui.closeKeyboard
import kotlin.math.abs
import kotlin.math.roundToInt

/** Holds the three panels and moves them; [PanelLayout] says where they go. */
class PanelView(
    context: Context,
    private val left: View,
    private val center: View,
    private val right: View,
    /** Whether a touch there belongs to the chat, like one that moves the cursor. */
    private val keepsDrag: (x: Float, y: Float) -> Boolean,
    /** Tells each panel which edges of the screen it touches. */
    private val giveEdges: (left: Edges, center: Edges, right: Edges) -> Unit,
    /** Called when a panel has opened or closed; true if the chat is covered. */
    private val settled: (covered: Boolean) -> Unit,
) : ViewGroup(context) {
    var place = Place.CENTER; private set
    private var layout = PanelLayout(density = resources.displayMetrics.density)
    private val shade = View(context)
    private var edges = Edges()
    private var offset = 0f
    private var animation: ValueAnimator? = null

    private val slop = ViewConfiguration.get(context).scaledTouchSlop
    private val fastest = ViewConfiguration.get(context).scaledMaximumFlingVelocity.toFloat()
    private var speed: VelocityTracker? = null
    private var downX = 0f
    private var downY = 0f
    /** Whether the touch may still become a drag. */
    private var undecided = false
    private var dragging = false
    /** Where a drag began, for one that catches a moving panel. */
    private var start = 0f

    init {
        setBackgroundColor(Palette.FOOTER)
        shade.setBackgroundColor(0x73000000)
        shade.contentDescription = "Back to the chat"
        shade.setOnClickListener { show(Place.CENTER) }
        for (panel in listOf(left, right, center, shade)) addView(panel)
        left.accessibilityPaneTitle = "Conversations"
        right.accessibilityPaneTitle = "People"
        // Beside a pinned list the chat slides below it. That is not meant to look like a card.
        left.outlineProvider = null
    }

    val hasRight get() = layout.hasRight
    /** Whether the place exists and is not always in view. */
    fun canOpen(place: Place) = layout.valid(place) == place

    /** Only rooms have a right panel. */
    fun setHasRight(has: Boolean) {
        if (has == layout.hasRight) return
        layout = layout.copy(hasRight = has)
        requestLayout()
        updateEdges()
        if (width > 0) show(place, haptic = false)
    }

    fun setEdges(new: Edges) { edges = new; updateEdges() }

    private fun updateEdges() = giveEdges(
        edges.copy(right = 0),
        edges.copy(left = if (layout.leftPinned) 0 else edges.left, right = if (layout.rightPinned) 0 else edges.right),
        edges.copy(left = 0),
    )

    /** Takes a place at once, before anything is on screen. */
    fun startAt(place: Place) { this.place = place }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val width = MeasureSpec.getSize(widthSpec)
        val height = MeasureSpec.getSize(heightSpec)
        setMeasuredDimension(width, height)
        if (width.toFloat() != layout.width) {
            layout = layout.copy(width = width.toFloat())
            updateEdges()
        }
        fun measure(view: View, wide: Float) =
            view.measure(MeasureSpec.makeMeasureSpec(wide.roundToInt(), MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(height, MeasureSpec.EXACTLY))
        measure(left, layout.leftWidth)
        measure(center, layout.centerWidth)
        measure(shade, layout.centerWidth)
        measure(right, layout.rightWidth)
    }

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
        val height = b - t
        val from = layout.centerStart.roundToInt()
        left.layout(0, 0, left.measuredWidth, height)
        center.layout(from, 0, from + center.measuredWidth, height)
        shade.layout(from, 0, from + shade.measuredWidth, height)
        right.layout(r - l - right.measuredWidth, 0, r - l, height)
        left.translationZ = if (layout.leftPinned) 1f else 0f
        if (changed) {
            // The size is new, so what was moving has another way to go.
            animation?.cancel()
            dragging = false
            place = layout.valid(place)
            move(layout.offset(place))
            settle()
        }
    }

    private fun move(to: Float) {
        offset = to
        center.translationX = to
        shade.translationX = to
        left.translationX = layout.leftShift(to)
        right.translationX = layout.rightShift(to)
        val full = abs(layout.offset(if (to > 0) Place.LEFT else Place.RIGHT))
        shade.alpha = if (full > 0) (abs(to) / full).coerceAtMost(1f) else 0f
        // Only what can be seen has to be drawn.
        see(shade, to != 0f)
        see(left, layout.leftPinned || to > 0)
        see(right, layout.rightPinned || to < 0)
    }

    private fun see(view: View, seen: Boolean) { val wanted = if (seen) VISIBLE else INVISIBLE; if (view.visibility != wanted) view.visibility = wanted }

    fun toggle(wanted: Place) = show(if (place == wanted) Place.CENTER else wanted)

    fun show(wanted: Place, velocity: Float = 0f, haptic: Boolean = true) {
        val new = layout.valid(wanted)
        if (new != Place.CENTER) closeKeyboard()
        if (new != place && haptic) performHapticFeedback(HapticFeedbackConstants.GESTURE_END)
        place = new
        val target = layout.offset(new)
        animation?.cancel()
        animation = null
        val distance = abs(target - offset)
        if (distance < 1 || !isLaidOut || !ValueAnimator.areAnimatorsEnabled()) move(target)
        else animation = ValueAnimator.ofFloat(offset, target).apply {
            // A flick goes on as fast as the finger was.
            duration = if (abs(velocity) > 500) (2500 * distance / abs(velocity)).toLong().coerceIn(120, 300) else 280
            interpolator = DecelerateInterpolator(1.8f)
            addUpdateListener { move(it.animatedValue as Float) }
            addListener(object : AnimatorListenerAdapter() {
                override fun onAnimationEnd(ended: Animator) { if (animation === ended) animation = null }
            })
            start()
        }
        settle()
    }

    /** Shows how it would look on the way to a place, for the back gesture. */
    fun preview(wanted: Place, progress: Float) {
        animation?.cancel()
        val from = layout.offset(place)
        move(from + (layout.offset(layout.valid(wanted)) - from) * progress * 0.25f)
    }

    /** Tells TalkBack and the engine what can be used now. */
    private fun settle() {
        val open = layout.offset(place) != 0f
        fun reachable(view: View, can: Boolean) {
            view.importantForAccessibility = if (can) IMPORTANT_FOR_ACCESSIBILITY_AUTO else IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
            (view as? ViewGroup)?.descendantFocusability = if (can) FOCUS_AFTER_DESCENDANTS else FOCUS_BLOCK_DESCENDANTS
        }
        reachable(center, !open)
        reachable(left, layout.leftPinned || place == Place.LEFT)
        reachable(right, layout.rightPinned || place == Place.RIGHT)
        shade.importantForAccessibility = if (open) IMPORTANT_FOR_ACCESSIBILITY_YES else IMPORTANT_FOR_ACCESSIBILITY_NO
        settled(open)
    }

    // Dragging. The messages take a touch that goes up or down, this one that
    // goes sideways; whichever is sure first keeps it. Touches at the very
    // edge belong to the system's back gesture, and never arrive here.

    override fun onInterceptTouchEvent(event: MotionEvent) = follow(event)

    @SuppressLint("ClickableViewAccessibility") // The shade is the button for this.
    override fun onTouchEvent(event: MotionEvent): Boolean {
        follow(event)
        return true
    }

    override fun requestDisallowInterceptTouchEvent(disallow: Boolean) {
        if (disallow) undecided = false
        super.requestDisallowInterceptTouchEvent(disallow)
    }

    private fun follow(event: MotionEvent): Boolean {
        // The panels move below the finger, so only places on the screen count.
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downX = event.x
                downY = event.y
                dragging = false
                undecided = !(offset == 0f && keepsDrag(event.x - center.x, event.y))
                speed?.recycle()
                speed = VelocityTracker.obtain().apply { addMovement(event) }
            }
            MotionEvent.ACTION_POINTER_DOWN -> undecided = false
            MotionEvent.ACTION_MOVE -> {
                speed?.addMovement(event)
                val (x, y) = Pair(event.x - downX, event.y - downY)
                if (dragging) move(layout.drag(place, start + x))
                else if (undecided && abs(x) > slop && abs(x) > abs(y) * 1.4f) begin(x)
                else if (abs(y) > slop * 2) undecided = false
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                speed?.computeCurrentVelocity(1000, fastest)
                val velocity = if (event.actionMasked == MotionEvent.ACTION_UP) speed?.xVelocity ?: 0f else 0f
                speed?.recycle()
                speed = null
                undecided = false
                if (dragging) {
                    dragging = false
                    show(layout.rest(place, offset, velocity), velocity)
                    return true
                }
            }
        }
        return dragging
    }

    private fun begin(x: Float) {
        undecided = false
        // From where the animation is now, or the place it rests.
        val from = offset - layout.offset(place)
        if (from == 0f && !layout.canDrag(place, x)) return
        animation?.cancel()
        animation = null
        dragging = true
        downX += x
        start = from
        closeKeyboard()
        parent?.requestDisallowInterceptTouchEvent(true)
    }

    override fun onDetachedFromWindow() {
        super.onDetachedFromWindow()
        animation?.cancel()
        speed?.recycle()
        speed = null
    }

    override fun shouldDelayChildPressedState() = false
}
