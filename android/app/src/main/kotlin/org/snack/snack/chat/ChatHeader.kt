package org.snack.snack.chat

import android.content.Context
import android.graphics.drawable.LayerDrawable
import android.text.InputType
import android.view.Gravity
import android.view.inputmethod.EditorInfo
import android.widget.LinearLayout
import android.widget.Switch
import org.snack.snack.AppModel
import org.snack.snack.R
import org.snack.snack.engine.Conversation
import org.snack.snack.engine.Notice
import org.snack.snack.panels.PanelLayout.Place
import org.snack.snack.ui.*

/** Everything above the messages: the title, notices and the find bar. */
class ChatHeader(context: Context, private val model: AppModel, private val toggle: (Place) -> Unit) : LinearLayout(context) {
    private val bar = row(context)
    private val menu = context.iconButton(R.drawable.menu, "Conversations") { toggle(Place.LEFT) }
    private val titles = column(context)
    private val title = context.label(17f, Palette.TEXT, true).oneLine()
    private val detail = context.label(12f, Palette.MUTED).oneLine()
    private val search = context.iconButton(R.drawable.search, "Search") { model.send(if (model.find.open) "find_close" else "find_open") }
    private val people = context.iconButton(R.drawable.people, "People") { toggle(Place.RIGHT) }
    private val find = FindBar(context, model)
    private val notices = column(context)
    private var shown = emptyList<Notice>()

    init {
        orientation = VERTICAL
        title.isAccessibilityHeading = true
        titles.addView(title)
        titles.addView(detail)
        titles.gravity = Gravity.CENTER_VERTICAL
        titles.background = touchable(null, dp(8).toFloat())
        titles.setOnClickListener { toggle(Place.RIGHT) }
        bar.minimumHeight = dp(50)
        bar.addView(menu, space(dp(48), dp(50)))
        bar.addView(titles, space(0, WRAP, 1f))
        bar.addView(search, space(dp(48), dp(50)))
        bar.addView(people, space(dp(48), dp(50)))
        addView(bar, space(FILL, WRAP))
        addView(find, space(FILL, WRAP))
        addView(context.line(), space(FILL, dp(1)))
        addView(notices, space(FILL, WRAP))
        update()
    }

    fun setEdges(edges: Edges) {
        bar.setPadding(dp(4) + edges.left, 0, dp(4) + edges.right, 0)
        find.setPadding(dp(12) + edges.left, 0, edges.right, dp(8))
    }

    /** A pinned list needs no button. */
    fun setMenu(shown: Boolean) {
        menu.show(shown)
        titles.setPadding(if (shown) 0 else dp(12), dp(4), 0, dp(4))
    }

    fun update() {
        val conversation = model.conversation
        val isRoom = conversation.kind == Conversation.Kind.ROOM
        val isOpen = conversation.kind != Conversation.Kind.NONE
        title.showText(when (conversation.kind) { Conversation.Kind.ROOM -> "# ${conversation.title}"; Conversation.Kind.CHAT -> conversation.title; else -> "Snack" })
        detail.showText(if (isOpen) conversation.detail.lineSequence().joinToString(" ") else null)
        titles.isClickable = isRoom
        titles.isFocusable = isRoom
        val unread = model.sidebar.unread
        menu.contentDescription = if (unread > 0) "Conversations, $unread unread" else "Conversations"
        menu.foreground = if (unread > 0) LayerDrawable(arrayOf(rounded(Palette.DANGER, dp(5).toFloat()))).apply {
            setLayerSize(0, dp(9), dp(9))
            setLayerGravity(0, Gravity.TOP or Gravity.END)
            setLayerInset(0, 0, dp(11), dp(9), 0)
        } else null
        search.show(isOpen)
        val closes = if (model.find.open) "Close search" else "Search"
        search.contentDescription = closes
        search.tooltipText = closes
        people.show(isRoom)
        people.contentDescription = "People, ${conversation.members}"
        find.update()
        val wanted = model.session.notices.take(3)
        if (wanted == shown) return
        shown = wanted
        notices.removeAllViews()
        for (notice in wanted) {
            notices.addView(NoticeView(context, notice, model::press), space(FILL, WRAP))
            notices.addView(context.line(), space(FILL, dp(1)))
        }
    }

    private class FindBar(context: Context, private val model: AppModel) : LinearLayout(context) {
        private val query = context.field("Find", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS, EditorInfo.IME_ACTION_SEARCH)
        private val result = context.label(12f, Palette.MUTED)
        private val previous = context.iconButton(R.drawable.up, "Previous result") { model.send("find_previous") }
        private val next = context.iconButton(R.drawable.down, "Next result") { model.send("find_next") }
        private val all = Switch(context).apply { text = "All conversations"; style(13f, Palette.DIM); minHeight = dp(48) }
        private val error = context.label(13f, Palette.DANGER_TEXT)
        private var isOpen = false
        private var applying = false

        init {
            orientation = VERTICAL
            visibility = GONE
            val line = row(context)
            val box = row(context)
            box.background = rounded(Palette.SURFACE, dp(10).toFloat())
            query.background = null
            query.minHeight = dp(44)
            query.isSaveEnabled = false
            result.pad(right = 12)
            result.accessibilityLiveRegion = ACCESSIBILITY_LIVE_REGION_POLITE
            box.addView(query, space(0, WRAP, 1f))
            box.addView(result, space(WRAP, WRAP))
            line.addView(box, space(0, WRAP, 1f))
            line.addView(previous, space(dp(48), dp(48)))
            line.addView(next, space(dp(48), dp(48)))
            line.addView(context.iconButton(R.drawable.close, "Close search") { model.send("find_close") }, space(dp(48), dp(48)))
            addView(line, space(FILL, WRAP))
            addView(all, space(FILL, WRAP).margins(right = dp(12)))
            addView(error, space(FILL, WRAP))
            query.onChange { if (!applying && it != model.find.query) model.send("find", "query" to it) }
            // Results are sorted from old to new and start at the newest.
            query.setOnEditorActionListener { _, _, _ -> model.send("find_next"); true }
            all.setOnCheckedChangeListener { _, on -> if (!applying && on != model.find.all) model.send("find_all", "all" to on) }
        }

        fun update() {
            val find = model.find
            show(find.open)
            applying = true
            if (find.open && !isOpen) query.setText(find.query)
            all.isChecked = find.all
            applying = false
            if (find.open && !isOpen) { query.setSelection(query.length()); query.openKeyboard() }
            if (!find.open && isOpen) closeKeyboard()
            isOpen = find.open
            result.showText(find.result)
            error.showText(find.error)
            for (button in listOf(previous, next)) { button.isEnabled = find.count > 0; button.alpha = if (find.count > 0) 1f else 0.4f }
        }
    }
}
