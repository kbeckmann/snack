package org.snack.snack.chat

import android.content.Context
import android.text.InputFilter
import android.text.InputType
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.LinearLayout
import org.snack.snack.AppModel
import org.snack.snack.R
import org.snack.snack.engine.Conversation
import org.snack.snack.ui.*

/** Writes messages. [DraftState] says how the draft is shared with the engine. */
class ComposerView(context: Context, private val model: AppModel, private val page: (down: Boolean) -> Unit) : LinearLayout(context) {
    /** Pasted text comes without its colors and sizes. */
    private class Field(context: Context) : EditText(context) {
        override fun onTextContextMenuItem(id: Int) = super.onTextContextMenuItem(if (id == android.R.id.paste) android.R.id.pasteAsPlainText else id)
    }

    private val box = LinearLayout(context)
    private val text = Field(context)
    private val complete = context.iconButton(R.drawable.at, "Complete a name", Palette.MUTED) { completeName(false) }
    private val button = context.iconButton(R.drawable.send, "Send", Palette.TEXT) { submit() }
    private var applying = false
    private val giveUp = Runnable { model.draft.waiting = false }

    init {
        gravity = Gravity.BOTTOM
        setBackgroundColor(Palette.WINDOW)
        text.style(16f, Palette.TEXT)
        text.setHintTextColor(Palette.MUTED)
        text.background = null
        text.pad(16, 12, 0, 12)
        text.minHeight = dp(48)
        text.gravity = Gravity.CENTER_VERTICAL
        text.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT
        // The keyboard should not learn from messages.
        text.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_FULLSCREEN or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
        text.importantForAutofill = IMPORTANT_FOR_AUTOFILL_NO
        // The model keeps the draft.
        text.isSaveEnabled = false
        text.filters = arrayOf(InputFilter { _, _, _, old, start, end -> if (model.draft.waiting && !applying) old.subSequence(start, end) else null })
        text.onChange { changed() }
        text.setOnKeyListener { _, _, event -> key(event) }

        box.gravity = Gravity.BOTTOM
        box.background = rounded(Palette.SURFACE, dp(24).toFloat())
        box.addView(text, space(0, WRAP, 1f))
        box.addView(complete, space(dp(48), dp(48)))
        button.background = touchable(rounded(Palette.STRONG, dp(24).toFloat()), dp(24).toFloat())
        addView(box, space(0, WRAP, 1f).margins(right = dp(8)))
        addView(button, space(dp(48), dp(48)))
        setEdges(Edges())
        apply()
    }

    fun setEdges(edges: Edges) = setPadding(dp(12) + edges.left, dp(6), dp(10) + edges.right, dp(6))

    /** How tall the text may get before it scrolls. */
    fun setMaximumHeight(height: Int) { val wanted = maxOf(dp(96), height); if (text.maxHeight != wanted) text.maxHeight = wanted }

    /** Whether a sideways drag there moves the cursor. */
    fun keepsDrag() = text.isFocused && text.length() > 0

    fun show(conversation: Conversation) {
        if (text.hint?.toString() != conversation.placeholder) text.hint = conversation.placeholder
        complete.show(conversation.kind == Conversation.Kind.ROOM)
    }

    /** Shows the draft that the engine sent. */
    fun apply() {
        removeCallbacks(giveUp)
        val draft = model.draft
        applying = true
        if (text.text.toString() != draft.text) text.setText(draft.text)
        text.setSelection(draft.cursor.coerceIn(0, text.length()))
        applying = false
        refresh()
    }

    private fun changed() {
        if (applying) return
        model.sendDraft("compose", draft())
        refresh()
    }

    private fun draft() = model.draft.changed(text.text.toString(), text.selectionEnd.coerceAtLeast(0))

    private fun refresh() {
        val ready = text.text.isNotBlank()
        button.isEnabled = ready
        button.alpha = if (ready) 1f else 0.5f
    }

    private fun submit() {
        if (model.draft.waiting || text.text.isBlank()) return
        text.clearComposingText()
        model.sendDraft("send", draft())
        performHapticFeedback(HapticFeedbackConstants.CONFIRM)
        // Until the draft is cleared, which takes a few milliseconds.
        model.draft.waiting = true
        removeCallbacks(giveUp)
        postDelayed(giveUp, 1000)
    }

    private fun completeName(backward: Boolean) {
        if (model.draft.waiting || complete.visibility != VISIBLE) return
        text.clearComposingText()
        model.sendDraft("complete", draft(), "backward" to backward)
        text.openKeyboard()
    }

    fun quote(id: Long) {
        model.sendDraft("quote", draft(), "id" to id)
        text.openKeyboard()
    }

    /** A keyboard with real keys: Return sends, Shift-Return starts a line, Tab completes. */
    private fun key(event: KeyEvent): Boolean {
        val isReal = event.flags and KeyEvent.FLAG_SOFT_KEYBOARD == 0 && event.deviceId != KeyCharacterMap.VIRTUAL_KEYBOARD
        // While a character is being composed, these keys belong to that.
        if (!isReal || BaseInputConnection.getComposingSpanStart(text.text) >= 0) return false
        val press = event.action == KeyEvent.ACTION_DOWN
        when (event.keyCode) {
            KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER -> { if (event.isShiftPressed) return false; if (press && event.repeatCount == 0) submit() }
            KeyEvent.KEYCODE_TAB -> { if (complete.visibility != VISIBLE || text.text.isBlank()) return false; if (press) completeName(event.isShiftPressed) }
            KeyEvent.KEYCODE_PAGE_UP, KeyEvent.KEYCODE_PAGE_DOWN -> if (press) page(event.keyCode == KeyEvent.KEYCODE_PAGE_DOWN)
            else -> return false
        }
        return true
    }

    override fun onDetachedFromWindow() {
        super.onDetachedFromWindow()
        removeCallbacks(giveUp)
        model.draft.waiting = false
    }
}
