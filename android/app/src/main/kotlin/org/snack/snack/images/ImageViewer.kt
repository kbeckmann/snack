package org.snack.snack.images

import android.animation.ValueAnimator
import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.drawable.AnimatedImageDrawable
import android.graphics.drawable.Drawable
import android.view.GestureDetector
import android.view.Gravity
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.VelocityTracker
import android.view.View
import android.view.ViewConfiguration
import android.view.accessibility.AccessibilityManager
import android.widget.FrameLayout
import android.widget.OverScroller
import org.snack.snack.R
import org.snack.snack.engine.Row
import org.snack.snack.ui.*
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.max
import kotlin.math.min

/** One image on the whole screen: pinch or double-tap to zoom, drag down or up
 * to close. */
@SuppressLint("ViewConstructor")
class ImageViewer(context: Context, val image: Row.Image, private val store: ImageStore, private val missing: () -> Unit, private val closed: () -> Unit) : FrameLayout(context) {
    private val picture = Picture(context)
    private val bar = row(context)
    private var isClosing = false
    private var request: ImageStore.Request? = null
    /** The size that was asked for. */
    private var pixels = 0
    /** Whether the image shown is the viewer's own, not one of the transcript. */
    private var isOwn = false

    init {
        setBackgroundColor(Color.BLACK)
        accessibilityPaneTitle = "Image"
        isClickable = true
        addView(picture, LayoutParams(FILL, FILL))
        fun button(icon: Int, label: String, action: () -> Unit) = context.iconButton(icon, label, Color.WHITE, action).apply {
            background = touchable(rounded(0x99191919.toInt(), dp(24).toFloat()), dp(24).toFloat())
        }
        bar.addView(button(R.drawable.close, "Close") { close() }, space(dp(48), dp(48)))
        bar.addView(View(context), space(0, 1, 1f))
        bar.addView(button(R.drawable.share, "Share") { ImageProvider.share(context, image.path) }, space(dp(48), dp(48)))
        addView(bar, LayoutParams(FILL, WRAP, Gravity.TOP))
        setEdges(Edges())
        alpha = 0f
    }

    /** Loads the image at the size it has on the screen, or larger once it is
     * zoomed. 3000 pixels stay sharp and take up to 36 MB. */
    private fun load(wanted: Int) {
        val new = min(wanted, min(3000, max(1, max(image.width, image.height))))
        if (new <= pixels) return
        pixels = new
        // The small one from the transcript, until the sharp one is there.
        if (picture.drawable == null) picture.drawable = store.preview(image.path)
        request?.cancel()
        request = store.load(image.path, new, keep = false) { loaded ->
            if (loaded == null) { missing(); close() } else show(loaded)
        }
    }

    private fun show(new: Drawable?) {
        val old = picture.drawable
        picture.drawable = new
        if (isOwn) store.free(old)
        isOwn = new != null
    }

    fun setEdges(edges: Edges) = bar.setPadding(dp(8) + edges.left, dp(4) + edges.top, dp(8) + edges.right, dp(8))

    fun close() {
        if (isClosing) return
        isClosing = true
        animate().alpha(0f).setDuration(150).withEndAction { closed() }
    }

    /** Shrinks a little under the back gesture. */
    fun preview(progress: Float) {
        picture.scaleX = 1 - 0.1f * progress
        picture.scaleY = picture.scaleX
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        animate().alpha(1f).setDuration(150)
    }

    override fun onDetachedFromWindow() {
        super.onDetachedFromWindow()
        request?.cancel()
        show(null)
    }

    private fun toggleBar() {
        // TalkBack needs the buttons.
        val shows = bar.alpha < 0.5f || context.getSystemService(AccessibilityManager::class.java).isTouchExplorationEnabled
        bar.visibility = VISIBLE
        bar.animate().alpha(if (shows) 1f else 0f).setDuration(200).withEndAction { bar.visibility = if (shows) VISIBLE else INVISIBLE }
    }

    private inner class Picture(context: Context) : View(context) {
        private val zoom = Zoom()
        private val scroller = OverScroller(context)
        private val slop = ViewConfiguration.get(context).scaledTouchSlop
        private var speed: VelocityTracker? = null
        private var downX = 0f
        private var downY = 0f
        /** How far the image was dragged to close it. */
        private var away = 0f
        private var dragging = false
        /** This touch had two fingers, so it does not close anything. */
        private var pinched = false
        private var animation: ValueAnimator? = null

        var drawable: Drawable? = null
            set(value) {
                (field as? AnimatedImageDrawable)?.stop()
                field?.callback = null
                field = value
                value?.callback = this
                if (value is AnimatedImageDrawable && ValueAnimator.areAnimatorsEnabled()) value.start()
                invalidate()
            }

        init { contentDescription = "Image"; isFocusable = true }

        private val pinch = ScaleGestureDetector(context, object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
            private var lastX = 0f
            private var lastY = 0f

            override fun onScaleBegin(detector: ScaleGestureDetector): Boolean {
                pinched = true
                lastX = detector.focusX
                lastY = detector.focusY
                return !dragging
            }

            override fun onScale(detector: ScaleGestureDetector): Boolean {
                zoom.move(detector.focusX - lastX, detector.focusY - lastY)
                lastX = detector.focusX
                lastY = detector.focusY
                scaleTo(zoom.scale * detector.scaleFactor, lastX, lastY)
                return true
            }
        }).apply { isQuickScaleEnabled = false }

        private val gestures = GestureDetector(context, object : GestureDetector.SimpleOnGestureListener() {
            override fun onDown(event: MotionEvent): Boolean { scroller.forceFinished(true); return true }
            override fun onSingleTapConfirmed(event: MotionEvent): Boolean { toggleBar(); return true }

            override fun onDoubleTap(event: MotionEvent): Boolean {
                val target = if (zoom.isFitted) min(zoom.maximum, 3f) else 1f
                animateTo(zoom.scale, target) { scaleTo(it, event.x, event.y) }
                return true
            }

            override fun onScroll(first: MotionEvent?, event: MotionEvent, x: Float, y: Float): Boolean {
                if (!zoom.isFitted && !pinch.isInProgress) { zoom.move(-x, -y); invalidate() }
                return true
            }

            override fun onFling(first: MotionEvent?, event: MotionEvent, x: Float, y: Float): Boolean {
                if (zoom.isFitted || pinched) return true
                val (rangeX, rangeY) = Pair(zoom.rangeX, zoom.rangeY)
                scroller.fling(zoom.x.toInt(), zoom.y.toInt(), x.toInt(), y.toInt(),
                    rangeX.start.toInt(), rangeX.endInclusive.toInt(), rangeY.start.toInt(), rangeY.endInclusive.toInt())
                postInvalidateOnAnimation()
                return true
            }
        })

        private fun scaleTo(wanted: Float, atX: Float, atY: Float) {
            zoom.scaleTo(wanted, atX, atY)
            if (zoom.scale > 1.2f) load(Int.MAX_VALUE)
            invalidate()
        }

        private fun animateTo(from: Float, to: Float, step: (Float) -> Unit) {
            animation?.cancel()
            if (!ValueAnimator.areAnimatorsEnabled()) return step(to)
            animation = ValueAnimator.ofFloat(from, to).apply { duration = 220; addUpdateListener { step(it.animatedValue as Float) }; start() }
        }

        override fun computeScroll() {
            if (!scroller.computeScrollOffset()) return
            zoom.moveTo(scroller.currX.toFloat(), scroller.currY.toFloat())
            postInvalidateOnAnimation()
        }

        override fun verifyDrawable(who: Drawable) = who === drawable || super.verifyDrawable(who)

        override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) {
            animation?.cancel()
            scroller.forceFinished(true)
            zoom.fit(image.width, image.height, width, height)
            if (width > 0 && height > 0) load(ceil(max(zoom.width, zoom.height)).toInt())
        }

        override fun onDraw(canvas: Canvas) {
            val drawable = drawable ?: return
            val width = max(1, drawable.intrinsicWidth)
            val height = max(1, drawable.intrinsicHeight)
            canvas.translate(zoom.x, zoom.y + away)
            canvas.scale(zoom.width * zoom.scale / width, zoom.height * zoom.scale / height)
            drawable.setBounds(0, 0, width, height)
            drawable.draw(canvas)
        }

        private fun drag(to: Float) {
            away = to
            val seen = max(0.2f, 1 - abs(to) / context.dp(400f))
            this@ImageViewer.setBackgroundColor(Color.argb((255 * seen).toInt(), 0, 0, 0))
            invalidate()
        }

        // Only while the whole image is in view, and only up or down; otherwise
        // a drag moves the image.
        @SuppressLint("ClickableViewAccessibility") // TalkBack has the buttons.
        override fun onTouchEvent(event: MotionEvent): Boolean {
            pinch.onTouchEvent(event)
            if (!dragging) gestures.onTouchEvent(event)
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    downX = event.x
                    downY = event.y
                    pinched = false
                    dragging = false
                    speed?.recycle()
                    speed = VelocityTracker.obtain().apply { addMovement(event) }
                }
                MotionEvent.ACTION_POINTER_DOWN -> pinched = true
                MotionEvent.ACTION_MOVE -> {
                    speed?.addMovement(event)
                    val (x, y) = Pair(event.x - downX, event.y - downY)
                    if (dragging) drag(y)
                    else if (!pinched && zoom.isFitted && abs(y) > slop && abs(y) > abs(x)) {
                        dragging = true
                        downY = event.y
                        animation?.cancel()
                    }
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                    speed?.computeCurrentVelocity(1000)
                    val velocity = speed?.yVelocity ?: 0f
                    speed?.recycle()
                    speed = null
                    if (dragging) {
                        dragging = false
                        val leaves = abs(away) > context.dp(110f) || (abs(velocity) > context.dp(900f) && velocity * away > 0)
                        if (event.actionMasked == MotionEvent.ACTION_UP && leaves) {
                            animateTo(away, if (away < 0) -height.toFloat() else height.toFloat()) { drag(it) }
                            close()
                        } else animateTo(away, 0f) { drag(it) }
                    }
                }
            }
            return true
        }

        override fun onDetachedFromWindow() {
            super.onDetachedFromWindow()
            animation?.cancel()
            speed?.recycle()
            speed = null
        }
    }
}
