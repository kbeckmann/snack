package org.snack.snack.ui

import android.app.AlertDialog
import android.content.Context
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.BaseAdapter
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import org.snack.snack.AppModel
import org.snack.snack.R
import org.snack.snack.engine.Conversation
import org.snack.snack.engine.Members

/** The right panel: what the room is about and who is in it. */
class MembersView(context: Context, private val model: AppModel) : FrameLayout(context) {
    private val list = plainList(context)
    private val head = column(context)
    private val title = context.label(20f, Palette.TEXT, true)
    private val topic = context.label(15f, Palette.DIM)
    private val notices = column(context)
    private val count = context.label(12f, Palette.MUTED, true)
    private val rows = Rows()
    private var shown: Conversation? = null
    private var open: AlertDialog? = null
    private var members = emptyList<Members.Member>()

    init {
        setBackgroundColor(Palette.SIDEBAR)
        title.isAccessibilityHeading = true
        count.isAccessibilityHeading = true
        topic.maxLines = 12
        topic.ellipsize = android.text.TextUtils.TruncateAt.END
        topic.setOnClickListener { open = Dialogs.text(context, title.text.toString(), model.conversation.detail) }
        head.pad(8, 14, 8, 4)
        head.addView(title)
        head.addView(topic, space(FILL, WRAP).margins(top = dp(8)))
        head.addView(notices)
        head.addView(count, space(FILL, WRAP).margins(top = dp(18)))
        list.addHeaderView(head, null, false)
        list.adapter = rows
        list.setOnItemClickListener { _, _, place, _ -> members.getOrNull(place - list.headerViewsCount)?.let(model::message) }
        addView(list, LayoutParams(FILL, FILL))
        setEdges(Edges())
        update()
    }

    /** The screen must not go before a dialog. */
    override fun onDetachedFromWindow() {
        super.onDetachedFromWindow()
        open?.dismiss()
    }

    fun setEdges(edges: Edges) = list.setPadding(dp(8), edges.top, dp(8) + edges.right, dp(16) + edges.bottom)

    fun update() {
        val conversation = model.conversation
        if (conversation != shown) {
            shown = conversation
            title.showText("# ${conversation.title}")
            topic.showText(conversation.detail)
            notices.removeAllViews()
            for (notice in conversation.notices) {
                val line = context.label(13f, Palette.WARNING, text = notice).apply {
                    setCompoundDrawablesRelativeWithIntrinsicBounds(R.drawable.shield, 0, 0, 0)
                    compoundDrawableTintList = android.content.res.ColorStateList.valueOf(Palette.WARNING)
                    compoundDrawablePadding = dp(8)
                    gravity = Gravity.CENTER_VERTICAL
                }
                notices.addView(line, space(FILL, WRAP).margins(top = dp(8)))
            }
        }
        if (members === model.members.members) return
        members = model.members.members
        count.showText("People (${members.size})")
        rows.notifyDataSetChanged()
    }

    private inner class Rows : BaseAdapter() {
        override fun getCount() = members.size
        override fun getItem(place: Int) = members[place]
        override fun getItemId(place: Int) = place.toLong()
        override fun areAllItemsEnabled() = false
        override fun isEnabled(place: Int) = members[place].jid != null
        override fun getView(place: Int, old: View?, parent: ViewGroup): View = (old as? MemberRow ?: MemberRow(context)).apply { show(members[place]) }
    }

    private class MemberRow(context: Context) : LinearLayout(context) {
        private val avatar = AvatarView(context, 32)
        private val name = context.label(16f, Palette.TEXT).oneLine()
        private val detail = context.label(12f, Palette.MUTED).oneLine()
        private val chat = ImageView(context).apply { setImageResource(R.drawable.chat); setColorFilter(Palette.MUTED) }
        private var member: Members.Member? = null

        init {
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = dp(48)
            pad(8, 2, 8, 2)
            addView(avatar, space(WRAP, WRAP).margins(right = dp(10)))
            val texts = column(context)
            texts.addView(name)
            texts.addView(detail)
            addView(texts, space(0, WRAP, 1f))
            addView(chat, space(dp(18), dp(18)).margins(left = dp(8)))
        }

        fun show(member: Members.Member) {
            this.member = member
            avatar.show(member.initials, member.color, when (member.presence) {
                Members.Presence.ONLINE -> Palette.ONLINE
                Members.Presence.AWAY -> Palette.AWAY
                Members.Presence.BUSY -> Palette.DANGER
            })
            name.showText(if (member.me) "${member.name} (you)" else member.name)
            detail.showText(member.detail)
            chat.show(member.jid != null)
            background = if (member.jid != null) touchable(null, dp(8).toFloat()) else null
        }

        override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
            super.onInitializeAccessibilityNodeInfo(info)
            val member = member ?: return
            info.stateDescription = member.presence.name.lowercase()
            if (member.jid != null) info.hintText = "Opens a direct chat"
        }
    }
}
