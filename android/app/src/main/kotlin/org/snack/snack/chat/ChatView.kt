package org.snack.snack.chat

import android.content.Context
import android.view.Gravity
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import org.snack.snack.AppModel
import org.snack.snack.R
import org.snack.snack.engine.Conversation
import org.snack.snack.engine.ScrollTarget
import org.snack.snack.images.ImageStore
import org.snack.snack.panels.PanelLayout.Place
import org.snack.snack.ui.*
import kotlin.math.max

/** The middle panel: header, messages and the text field. */
class ChatView(context: Context, private val model: AppModel, store: ImageStore, actions: MessageActions, toggle: (Place) -> Unit) : ViewGroup(context) {
    private val header = ChatHeader(context, model, toggle)
    private val transcript = TranscriptView(context, store, actions)
    private val composer = ComposerView(context, model) { transcript.page(it) }
    private val jump = context.iconButton(R.drawable.down, "Go to the newest message", Palette.TEXT) { transcript.scrollToEnd(true) }
    private val empty = LinearLayout(context)
    private val emptyTitle = context.label(20f, Palette.TEXT, true)
    private val emptyDetail = context.label(15f, Palette.MUTED)
    private val list = context.button("Show conversations") { toggle(Place.LEFT) }
    private var edges = Edges()
    private var shownView = -1L

    /** How much the keyboard covers now; it changes while that moves. */
    var keyboard = 0
        set(value) { if (field != value) { field = value; requestLayout() } }

    init {
        setBackgroundColor(Palette.WINDOW)
        accessibilityPaneTitle = "Chat"
        empty.orientation = LinearLayout.VERTICAL
        empty.gravity = Gravity.CENTER
        empty.pad(24, 24, 24, 24)
        empty.addView(ImageView(context).apply { setImageResource(R.drawable.chat); setColorFilter(Palette.BORDER) }, space(dp(48), dp(48)))
        for (text in listOf(emptyTitle, emptyDetail)) { text.gravity = Gravity.CENTER; empty.addView(text, space(WRAP, WRAP).margins(top = dp(10))) }
        empty.addView(list, space(WRAP, WRAP).margins(top = dp(18)))
        jump.background = touchable(rounded(Palette.RAISED, dp(24).toFloat()), dp(24).toFloat())
        jump.show(false)
        for (part in listOf(transcript, empty, composer, header)) addView(part)
        addView(jump, FrameLayout.LayoutParams(dp(48), dp(48)))
        transcript.onAway = { jump.show(it && transcript.visibility == VISIBLE) }
        transcript.onScroll = { bottom, top -> model.send("scrolled", "view" to model.transcript.view, "bottom" to bottom, "top" to top) }
        conversationChanged()
        transcriptChanged()
        model.place?.let { (view, anchor) -> if (view == model.transcript.view) transcript.goTo(anchor) }
        model.place = null
    }

    /** Remembers the place in the messages for the next view. */
    fun keepPlace() { model.place = transcript.place()?.let { Pair(model.transcript.view, it) } }

    fun setEdges(edges: Edges) {
        this.edges = edges
        header.setEdges(edges)
        composer.setEdges(edges)
        requestLayout()
    }

    fun setPinned(listIsPinned: Boolean) {
        header.setMenu(!listIsPinned)
        list.show(!listIsPinned)
    }

    fun keepsDrag(x: Float, y: Float) = composer.visibility == VISIBLE && composer.keepsDrag() && y >= composer.top && x in 0f..width.toFloat()

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val width = MeasureSpec.getSize(widthSpec)
        val height = MeasureSpec.getSize(heightSpec)
        setMeasuredDimension(width, height)
        val wide = MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY)
        val space = height - edges.top - max(edges.bottom, keyboard)
        composer.setMaximumHeight(space * 3 / 10)
        header.measure(wide, MeasureSpec.makeMeasureSpec(max(0, space), MeasureSpec.AT_MOST))
        composer.measure(wide, MeasureSpec.makeMeasureSpec(max(0, space), MeasureSpec.AT_MOST))
        val rest = max(0, space - header.measuredHeight)
        val beside = MeasureSpec.makeMeasureSpec(max(0, width - edges.left - edges.right), MeasureSpec.EXACTLY)
        transcript.measure(beside, MeasureSpec.makeMeasureSpec(max(0, rest - composer.measuredHeight), MeasureSpec.EXACTLY))
        empty.measure(beside, MeasureSpec.makeMeasureSpec(rest, MeasureSpec.EXACTLY))
        val button = MeasureSpec.makeMeasureSpec(dp(48), MeasureSpec.EXACTLY)
        jump.measure(button, button)
    }

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
        val width = r - l
        val height = b - t
        header.layout(0, edges.top, width, edges.top + header.measuredHeight)
        val end = height - max(edges.bottom, keyboard)
        composer.layout(0, end - composer.measuredHeight, width, end)
        transcript.layout(edges.left, header.bottom, edges.left + transcript.measuredWidth, header.bottom + transcript.measuredHeight)
        empty.layout(edges.left, header.bottom, edges.left + empty.measuredWidth, header.bottom + empty.measuredHeight)
        val x = transcript.right - dp(62)
        val y = transcript.bottom - dp(62)
        jump.layout(x, y, x + dp(48), y + dp(48))
    }

    fun headerChanged() = header.update()

    fun conversationChanged() {
        val conversation = model.conversation
        val open = conversation.kind != Conversation.Kind.NONE
        if (!open && composer.visibility == VISIBLE) composer.closeKeyboard()
        transcript.show(open)
        composer.show(open)
        empty.show(!open)
        if (!open) jump.show(false)
        emptyTitle.showText(conversation.title)
        emptyDetail.showText(conversation.detail)
        composer.show(conversation)
        header.update()
    }

    fun transcriptChanged() {
        if (model.transcript.view != shownView) {
            shownView = model.transcript.view
            transcript.reset()
        }
        transcript.show(model.transcript.rows)
        transcript.reportAgain()
    }

    fun composerChanged() = composer.apply()
    fun timesChanged() = transcript.timesChanged()
    fun quote(id: Long) = composer.quote(id)

    fun scrollTo(target: ScrollTarget) {
        if (target.view != model.transcript.view) return
        val (row, token) = Pair(target.row, target.token)
        val bottom = if (row == null) { transcript.scrollToEnd(true); true } else transcript.scrollTo(row) ?: false
        // Answered in any case: the engine ignores scrolling until then.
        if (token != null) model.send("found", "token" to token, "bottom" to bottom)
        transcript.reportAgain()
    }
}
