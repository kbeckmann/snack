package org.snack.snack.chat

import android.animation.ValueAnimator
import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Rect
import android.graphics.drawable.AnimatedImageDrawable
import android.graphics.drawable.Drawable
import android.os.Bundle
import android.os.SystemClock
import android.view.ContextMenu
import android.view.GestureDetector
import android.view.MotionEvent
import android.view.View
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction
import org.snack.snack.R
import org.snack.snack.engine.Row
import org.snack.snack.images.ImageStore
import org.snack.snack.ui.AvatarView
import org.snack.snack.ui.Palette
import org.snack.snack.ui.closeKeyboard
import org.snack.snack.ui.dp
import kotlin.math.max

/** What a message can ask for. */
interface MessageActions {
    fun openLink(link: String)
    fun openImage(image: Row.Image)
    fun imageMissing(image: Row.Image)
    fun openText(row: Row)
    fun quote(row: Row)
    fun copy(text: String)
}

/** One row of the transcript. It draws its parts itself, so that a long list
 * needs few views. */
class RowView(context: Context, private val store: ImageStore, private val actions: MessageActions) : View(context) {
    /** An image of the row that is loading or loaded. */
    private inner class Picture(val image: Row.Image, val pixels: Int) {
        var drawable: Drawable? = null
        val request: ImageStore.Request = store.load(image.path, pixels) { loaded ->
            if (loaded == null) actions.imageMissing(image)
            drawable = loaded
            loaded?.callback = this@RowView
            play()
            invalidate()
        }
    }

    var layout: RowLayout? = null; private set
    val row get() = layout?.row
    private var metrics: Metrics? = null
    private var pictures = emptyList<Picture>()
    private var isSeen = false
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val clip = Path()
    private val touches = GestureDetector(context, object : GestureDetector.SimpleOnGestureListener() {
        override fun onDown(event: MotionEvent) = true
        override fun onSingleTapUp(event: MotionEvent): Boolean { tap(event.x.toInt(), event.y.toInt()); return true }
        override fun onLongPress(event: MotionEvent) {
            touched = Pair(event.x.toInt(), event.y.toInt())
            // The finger may slip below the menu.
            parent.requestDisallowInterceptTouchEvent(true)
            performLongClick(event.x, event.y)
        }
    })
    /** Where the finger was, for the menu. */
    private var touched: Pair<Int, Int>? = null

    init { setOnCreateContextMenuListener { menu, _, _ -> fillMenu(menu) } }

    fun show(new: RowLayout, metrics: Metrics) {
        if (new === layout) return
        layout = new
        this.metrics = metrics
        isLongClickable = new.row.kind == Row.Kind.MESSAGE
        isAccessibilityHeading = new.row.kind != Row.Kind.MESSAGE && new.row.kind != Row.Kind.EVENT
        isScreenReaderFocusable = true
        contentDescription = describe(new.row)
        // An image that is there already stays: a message can change around it.
        val old = pictures.toMutableList()
        pictures = new.row.images.mapIndexed { index, image ->
            // In steps, so that a small change of width loads nothing new.
            val pixels = (max(new.images[index].width(), new.images[index].height()) + 63) / 64 * 64
            val same = old.firstOrNull { it.image.path == image.path && it.pixels >= pixels }
            if (same != null) same.also { old.remove(it) } else Picture(image, pixels)
        }
        for (picture in old) forget(picture)
        play()
        invalidate()
    }

    fun clear() {
        for (picture in pictures) forget(picture)
        pictures = emptyList()
        layout = null
        touched = null
    }

    private fun forget(picture: Picture) {
        picture.request.cancel()
        (picture.drawable as? AnimatedImageDrawable)?.stop()
        picture.drawable?.callback = null
    }

    // Images move only on screen, and not if the phone is set to show less motion.

    private fun play() {
        val plays = isSeen && ValueAnimator.areAnimatorsEnabled()
        for (picture in pictures) {
            val image = picture.drawable as? AnimatedImageDrawable ?: continue
            if (plays && !image.isRunning) image.start() else if (!plays && image.isRunning) image.stop()
        }
    }

    override fun onVisibilityAggregated(visible: Boolean) {
        super.onVisibilityAggregated(visible)
        isSeen = visible
        play()
    }

    override fun verifyDrawable(who: Drawable) = pictures.any { it.drawable === who } || super.verifyDrawable(who)

    override fun onDraw(canvas: Canvas) {
        val layout = layout ?: return
        val metrics = metrics ?: return
        if (layout.row.kind == Row.Kind.MESSAGE) drawMessage(canvas, layout, metrics) else drawLine(canvas, layout, metrics)
    }

    private fun Canvas.at(x: Int, y: Int, draw: () -> Unit) {
        val before = save()
        translate(x.toFloat(), y.toFloat())
        draw()
        restoreToCount(before)
    }

    private fun drawMessage(canvas: Canvas, layout: RowLayout, metrics: Metrics) {
        val row = layout.row
        val back = when (row.hit) { 2 -> Palette.CURRENT_MATCH; 1 -> Palette.MATCH; else -> if (row.mention) Palette.MENTION else 0 }
        if (back != 0) canvas.drawColor(back)
        if (row.head) {
            val radius = metrics.avatar / 2f
            AvatarView.draw(canvas, metrics.initials, metrics.margin + radius, layout.avatarY + radius, radius, row.initials, row.color)
            canvas.at(metrics.textX, layout.nameY) { layout.name?.draw(canvas) }
        }
        layout.body?.let { body ->
            canvas.at(metrics.textX, layout.bodyY) {
                // A message on its way is dimmed until it is sent.
                if (row.badge != null && !row.failed) canvas.saveLayerAlpha(0f, 0f, metrics.textWidth.toFloat(), body.height.toFloat(), 153)
                body.draw(canvas)
            }
        }
        layout.more?.let { place ->
            layout.moreText?.let { text -> canvas.at(place.left, place.centerY() - text.height / 2) { text.draw(canvas) } }
        }
        for ((index, picture) in pictures.withIndex()) layout.images.getOrNull(index)?.let { drawPicture(canvas, picture.drawable, it) }
        layout.badge?.let { canvas.at(metrics.textX, layout.badgeY) { it.draw(canvas) } }
    }

    private fun drawPicture(canvas: Canvas, drawable: Drawable?, place: Rect) {
        val radius = context.dp(8f)
        if (drawable == null) {
            paint.color = Palette.SURFACE
            canvas.drawRoundRect(place.left.toFloat(), place.top.toFloat(), place.right.toFloat(), place.bottom.toFloat(), radius, radius, paint)
            return
        }
        canvas.save()
        clip.rewind()
        clip.addRoundRect(place.left.toFloat(), place.top.toFloat(), place.right.toFloat(), place.bottom.toFloat(), radius, radius, Path.Direction.CW)
        canvas.clipPath(clip)
        canvas.drawColor(Palette.SURFACE)
        // It fills its place; only very thin images lose something.
        val (width, height) = Pair(max(1, drawable.intrinsicWidth), max(1, drawable.intrinsicHeight))
        val scale = max(place.width() / width.toFloat(), place.height() / height.toFloat())
        canvas.translate(place.exactCenterX(), place.exactCenterY())
        canvas.scale(scale, scale)
        canvas.translate(-width / 2f, -height / 2f)
        drawable.setBounds(0, 0, width, height)
        drawable.draw(canvas)
        canvas.restore()
    }

    private fun drawLine(canvas: Canvas, layout: RowLayout, metrics: Metrics) {
        val row = layout.row
        if (row.kind == Row.Kind.OLDER) {
            val radius = context.dp(8f)
            paint.style = Paint.Style.STROKE
            paint.strokeWidth = context.dp(2f)
            paint.color = Palette.MUTED
            val turn = if (ValueAnimator.areAnimatorsEnabled()) (SystemClock.uptimeMillis() % 1000) * 0.36f else 0f
            canvas.drawArc(width / 2f - radius, height / 2f - radius, width / 2f + radius, height / 2f + radius, turn, 270f, false, paint)
            paint.style = Paint.Style.FILL
            if (isSeen && ValueAnimator.areAnimatorsEnabled()) postInvalidateOnAnimation()
            return
        }
        val text = layout.line ?: return
        canvas.at(layout.lineX, (height - text.height) / 2) { text.draw(canvas) }
        if (row.kind == Row.Kind.EVENT) return
        paint.color = when (row.kind) { Row.Kind.DAY -> Palette.BORDER; Row.Kind.NEW -> Palette.DANGER_TEXT; else -> Palette.ACCENT }
        val (middle, thick, gap) = Triple(height / 2f, context.dp(1f), context.dp(10f))
        val end = layout.lineX - gap
        canvas.drawRect(metrics.margin.toFloat(), middle, max(metrics.margin.toFloat(), end), middle + thick, paint)
        canvas.drawRect(width - max(metrics.margin.toFloat(), end), middle, (width - metrics.margin).toFloat(), middle + thick, paint)
    }

    // Touches

    @SuppressLint("ClickableViewAccessibility") // TalkBack gets actions of its own.
    override fun onTouchEvent(event: MotionEvent) = touches.onTouchEvent(event)

    private fun tap(x: Int, y: Int) {
        val layout = layout ?: return
        val image = image(x, y)
        val link = layout.link(x, y)
        when {
            image != null -> actions.openImage(image)
            link != null -> actions.openLink(link)
            layout.more?.contains(x, y) == true -> actions.openText(layout.row)
            else -> closeKeyboard()
        }
    }

    private fun image(x: Int, y: Int): Row.Image? = layout?.let { layout -> layout.row.images.getOrNull(layout.images.indexOfFirst { it.contains(x, y) }) }

    private fun fillMenu(menu: ContextMenu) {
        val row = row?.takeIf { it.kind == Row.Kind.MESSAGE } ?: return
        fun item(title: String, action: () -> Unit) { menu.add(title).setOnMenuItemClickListener { action(); true } }
        val link = touched?.let { (x, y) -> image(x, y)?.url ?: layout?.link(x, y) }
        touched = null
        if (link != null) {
            item("Open Link") { actions.openLink(link) }
            item("Copy Link") { actions.copy(link) }
        }
        item("Copy") { actions.copy(row.text) }
        // Messages that are not stored yet have no number to quote them by.
        if (row.message > 0) item("Quote") { actions.quote(row) }
        item("Select Text") { actions.openText(row) }
    }

    // TalkBack

    private fun describe(row: Row): String {
        if (row.kind == Row.Kind.OLDER) return "Earlier messages are being loaded"
        if (row.kind == Row.Kind.DAY) return Times.day(row.time)
        if (row.kind != Row.Kind.MESSAGE) return row.text
        val images = when (row.images.size) { 0 -> ""; 1 -> "1 image"; else -> "${row.images.size} images" }
        return listOf(row.from, if (row.isOnlyImage) "" else row.text, images, row.badge.orEmpty(), Times.clock(context, row.time))
            .filter { it.isNotEmpty() }.joinToString(", ")
    }

    private fun otherLinks(row: Row) = row.links.map(row::link).filter { link -> row.images.none { it.url == link } }.distinct()

    override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
        super.onInitializeAccessibilityNodeInfo(info)
        val row = row?.takeIf { it.kind == Row.Kind.MESSAGE } ?: return
        for ((link, id) in otherLinks(row).zip(linkIds)) info.addAction(AccessibilityAction(id, "Open $link"))
        for ((index, id) in imageIds.take(row.images.size).withIndex()) {
            info.addAction(AccessibilityAction(id, if (row.images.size == 1) "Open image" else "Open image ${index + 1}"))
        }
        if (layout?.more != null) info.addAction(AccessibilityAction(R.id.action_whole, "Show the whole message"))
        info.addAction(AccessibilityAction(R.id.action_copy, "Copy"))
        if (row.message > 0) info.addAction(AccessibilityAction(R.id.action_quote, "Quote"))
    }

    override fun performAccessibilityAction(action: Int, arguments: Bundle?): Boolean {
        val row = row?.takeIf { it.kind == Row.Kind.MESSAGE } ?: return super.performAccessibilityAction(action, arguments)
        when (action) {
            R.id.action_copy -> actions.copy(row.text)
            R.id.action_quote -> actions.quote(row)
            R.id.action_whole -> actions.openText(row)
            in linkIds -> actions.openLink(otherLinks(row).getOrNull(linkIds.indexOf(action)) ?: return false)
            in imageIds -> actions.openImage(row.images.getOrNull(imageIds.indexOf(action)) ?: return false)
            else -> return super.performAccessibilityAction(action, arguments)
        }
        return true
    }

    private companion object {
        val linkIds = listOf(R.id.action_link_1, R.id.action_link_2, R.id.action_link_3, R.id.action_link_4)
        val imageIds = listOf(R.id.action_image_1, R.id.action_image_2, R.id.action_image_3, R.id.action_image_4)
    }
}
