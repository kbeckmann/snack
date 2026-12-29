package org.snack.snack.ui

import android.content.Context
import android.graphics.drawable.ColorDrawable
import android.view.ContextMenu
import android.view.Gravity
import android.view.Menu
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.AdapterView
import android.widget.BaseAdapter
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.PopupMenu
import android.widget.TextView
import org.snack.snack.AppModel
import org.snack.snack.R
import org.snack.snack.chat.Times
import org.snack.snack.engine.Sidebar
import org.snack.snack.phone.StayConnected

/** A list without lines, whose rows show touches themselves. */
fun plainList(context: Context) = ListView(context).apply {
    divider = null
    dividerHeight = 0
    selector = ColorDrawable(0)
    clipToPadding = false
    scrollBarStyle = View.SCROLLBARS_OUTSIDE_OVERLAY
    setBackgroundColor(Palette.SIDEBAR)
}

/** The left panel: rooms, direct chats and the account. */
class SidebarView(context: Context, private val model: AppModel, private val join: () -> Unit) : LinearLayout(context) {
    private sealed interface Item {
        data class Title(val group: Sidebar.Group) : Item
        data class Entry(val row: Sidebar.Row) : Item
        data class Nothing(val text: String) : Item
    }

    private val top = row(context)
    private val server = context.label(17f, Palette.TEXT, true).oneLine()
    private val list = plainList(context)
    private val account = row(context)
    private val avatar = AvatarView(context, 34)
    private val name = context.label(15f, Palette.TEXT, true).oneLine()
    private val state = context.label(12f, Palette.ONLINE).oneLine()
    private var items = emptyList<Item>()
    private var showsEarlier = false
    private var shown: Sidebar? = null
    /** Closes the open menu or question; the screen must not go before it. */
    private var closeOpen: () -> Unit = {}

    init {
        orientation = VERTICAL
        setBackgroundColor(Palette.SIDEBAR)
        server.isAccessibilityHeading = true
        top.addView(server, space(0, WRAP, 1f))
        top.addView(context.iconButton(R.drawable.add, "Join a room", action = join), space(dp(48), dp(50)))
        addView(top, space(FILL, WRAP))
        addView(context.line(), space(FILL, dp(1)))
        list.pad(8, 0, 8, 8)
        list.adapter = Rows()
        list.setOnItemClickListener { _, _, place, _ -> click(items[place]) }
        list.setOnCreateContextMenuListener { menu, _, info -> menu(menu, info) }
        addView(list, space(FILL, 0, 1f))

        account.setBackgroundColor(Palette.FOOTER)
        val texts = column(context)
        texts.addView(name)
        texts.addView(state)
        account.addView(avatar, space(WRAP, WRAP).margins(right = dp(10)))
        account.addView(texts, space(0, WRAP, 1f))
        lateinit var more: View
        more = context.iconButton(R.drawable.account, "Account") { accountMenu(more) }
        account.addView(more, space(dp(48), dp(48)))
        addView(account, space(FILL, WRAP))
        setEdges(Edges())
        update()
    }

    fun setEdges(edges: Edges) {
        top.setPadding(dp(16) + edges.left, edges.top, dp(4), 0)
        list.setPadding(dp(8) + edges.left, 0, dp(8), dp(8))
        account.setPadding(dp(14) + edges.left, dp(6), dp(4), dp(6) + edges.bottom)
    }

    fun update() {
        val session = model.session
        avatar.show(session.initials, session.color)
        name.showText(session.name)
        state.showText(if (session.reconnecting) "Reconnecting…" else "Online")
        state.setTextColor(if (session.reconnecting) Palette.AWAY else Palette.ONLINE)
        if (shown == model.sidebar) return
        shown = model.sidebar
        server.showText(model.sidebar.server)
        updateItems()
    }

    fun timesChanged() = (list.adapter as Rows).notifyDataSetChanged()

    private fun updateItems() {
        items = model.sidebar.groups.flatMap { group ->
            val rows: List<Item> = when {
                group.kind == Sidebar.Group.Kind.EARLIER && !showsEarlier -> emptyList()
                group.rows.isNotEmpty() -> group.rows.map { Item.Entry(it) }
                group.kind == Sidebar.Group.Kind.ROOMS -> listOf(Item.Nothing("No rooms yet. Join one with +."))
                else -> listOf(Item.Nothing("Message someone from a room's list of people."))
            }
            listOf(Item.Title(group)) + rows
        }
        timesChanged()
    }

    override fun onDetachedFromWindow() {
        super.onDetachedFromWindow()
        closeOpen()
    }

    private fun ask(question: String, action: String, confirmed: () -> Unit) {
        closeOpen = Dialogs.confirm(context, question, action, confirmed)::dismiss
    }

    private fun click(item: Item) {
        when (item) {
            is Item.Title -> if (item.group.kind == Sidebar.Group.Kind.EARLIER) { showsEarlier = !showsEarlier; updateItems() }
            is Item.Entry -> model.open(item.row)
            is Item.Nothing -> {}
        }
    }

    private fun ContextMenu.item(title: String, action: () -> Unit) { add(title).setOnMenuItemClickListener { action(); true } }

    private fun menu(menu: ContextMenu, info: ContextMenu.ContextMenuInfo?) {
        val row = ((info as? AdapterView.AdapterContextMenuInfo)?.position?.let(items::getOrNull) as? Item.Entry)?.row ?: return
        menu.setHeaderTitle(row.title)
        when (row.kind) {
            Sidebar.Row.Kind.ROOM -> menu.item("Leave Room") {
                ask("Leave ${row.title}?", "Leave Room") { model.send("close", "jid" to row.jid) }
            }
            Sidebar.Row.Kind.CHAT -> menu.item("Close Chat") { model.send("close", "jid" to row.jid) }
            Sidebar.Row.Kind.PENDING -> {
                if (row.failed) menu.item("Retry Join") { model.send("retry_join", "jid" to row.jid) }
                menu.item("Remove Room") { model.send("close", "jid" to row.jid) }
            }
            Sidebar.Row.Kind.EARLIER -> menu.item("Open Chat") { model.open(row) }
        }
    }

    private fun accountMenu(anchor: View) {
        PopupMenu(context, anchor, Gravity.END).apply {
            menu.add(model.session.jid).isEnabled = false
            fun item(title: String, action: () -> Unit) { menu.add(Menu.NONE, Menu.NONE, Menu.NONE, title).setOnMenuItemClickListener { action(); true } }
            if (model.session.reconnecting) item("Reconnect Now") { model.send("reconnect") }
            menu.add("Stay Connected").setCheckable(true).setChecked(model.staysConnected).setOnMenuItemClickListener {
                model.staysConnected = !model.staysConnected
                StayConnected.askToRun(context, again = true)
                true
            }
            item("Log Out") { model.send("disconnect") }
            item("Log Out and Forget Password") {
                ask("Forget the saved password on this device?", "Log Out and Forget") {
                    model.send("disconnect")
                    model.send("forget_login")
                }
            }
            closeOpen = this::dismiss
        }.show()
    }

    private inner class Rows : BaseAdapter() {
        override fun getCount() = items.size
        override fun getItem(place: Int) = items[place]
        override fun getItemId(place: Int) = place.toLong()
        override fun getViewTypeCount() = 3
        override fun getItemViewType(place: Int) = when (items[place]) { is Item.Title -> 0; is Item.Entry -> 1; is Item.Nothing -> 2 }
        override fun areAllItemsEnabled() = false
        override fun isEnabled(place: Int) = when (val item = items[place]) {
            is Item.Title -> item.group.kind == Sidebar.Group.Kind.EARLIER
            is Item.Entry -> true
            is Item.Nothing -> false
        }

        override fun getView(place: Int, old: View?, parent: ViewGroup): View = when (val item = items[place]) {
            is Item.Title -> (old as? TitleRow ?: TitleRow(context)).apply { show(item.group, showsEarlier) }
            is Item.Entry -> (old as? EntryRow ?: EntryRow(context)).apply { show(item.row) }
            is Item.Nothing -> (old as? TextView ?: context.label(13f, Palette.MUTED).apply { pad(8, 0, 8, 6) }).apply { text = item.text }
        }
    }

    private class TitleRow(context: Context) : LinearLayout(context) {
        private val title = context.label(12f, Palette.MUTED, true).oneLine()
        private val arrow = ImageView(context).apply { setImageResource(R.drawable.right); setColorFilter(Palette.MUTED) }
        private var state: Boolean? = null

        init {
            gravity = Gravity.CENTER_VERTICAL
            pad(8, 14, 8, 4)
            addView(title)
            addView(arrow, space(dp(16), dp(16)).margins(left = dp(4)))
            isAccessibilityHeading = true
        }

        fun show(group: Sidebar.Group, open: Boolean) {
            title.showText(group.title)
            val folds = group.kind == Sidebar.Group.Kind.EARLIER
            arrow.show(folds)
            arrow.rotation = if (open) 90f else 0f
            state = if (folds) open else null
            minimumHeight = if (folds) dp(48) else 0
        }

        override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
            super.onInitializeAccessibilityNodeInfo(info)
            state?.let { info.stateDescription = if (it) "Shown" else "Hidden" }
        }
    }

    private class EntryRow(context: Context) : LinearLayout(context) {
        private val sign = FrameLayout(context)
        private val hash = ImageView(context).apply { setImageResource(R.drawable.room); setColorFilter(Palette.MUTED) }
        private val avatar = AvatarView(context, 26)
        private val title = context.label(16f, Palette.DIM).oneLine()
        private val detail = context.label(12f, Palette.MUTED).oneLine()
        private val time = context.label(12f, Palette.MUTED)
        private val dot = View(context).apply { background = rounded(Palette.WARNING, dp(5).toFloat()) }
        private var row: Sidebar.Row? = null

        init {
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = dp(48)
            pad(8, 2, 8, 2)
            sign.addView(hash, FrameLayout.LayoutParams(dp(20), dp(20), Gravity.CENTER))
            sign.addView(avatar, FrameLayout.LayoutParams(WRAP, WRAP, Gravity.CENTER))
            addView(sign, space(dp(26), dp(26)).margins(right = dp(10)))
            val texts = column(context)
            texts.addView(title)
            texts.addView(detail)
            addView(texts, space(0, WRAP, 1f))
            addView(time, space(WRAP, WRAP).margins(left = dp(8)))
            addView(dot, space(dp(9), dp(9)).margins(left = dp(8)))
        }

        fun show(row: Sidebar.Row) {
            this.row = row
            val isRoom = row.kind == Sidebar.Row.Kind.ROOM || row.kind == Sidebar.Row.Kind.PENDING
            hash.show(isRoom)
            avatar.show(!isRoom)
            avatar.show(row.initials, row.color)
            title.showText(row.title)
            title.style(16f, when {
                row.unread || row.active -> Palette.TEXT
                row.kind == Sidebar.Row.Kind.ROOM || row.kind == Sidebar.Row.Kind.CHAT -> Palette.DIM
                else -> Palette.MUTED
            }, row.unread)
            detail.showText(row.detail)
            detail.setTextColor(if (row.failed) Palette.DANGER_TEXT else Palette.MUTED)
            time.showText(row.time?.let { Times.recent(context, it) })
            dot.show(row.unread)
            background = touchable(if (row.active) rounded(Palette.SELECTED, dp(8).toFloat()) else null, dp(8).toFloat())
        }

        override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
            super.onInitializeAccessibilityNodeInfo(info)
            val row = row ?: return
            info.isSelected = row.active
            if (row.unread) info.stateDescription = "Unread"
        }
    }
}
