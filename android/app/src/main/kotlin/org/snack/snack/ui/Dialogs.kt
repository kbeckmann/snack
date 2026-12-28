package org.snack.snack.ui

import android.app.AlertDialog
import android.content.Context
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.ScrollView
import android.widget.Switch
import org.snack.snack.AppModel

/** Calls back after every change of a text. */
fun EditText.onChange(changed: (String) -> Unit) = addTextChangedListener(object : TextWatcher {
    override fun beforeTextChanged(text: CharSequence, start: Int, count: Int, after: Int) {}
    override fun onTextChanged(text: CharSequence, start: Int, before: Int, count: Int) {}
    override fun afterTextChanged(text: Editable) = changed(text.toString())
})

/** A text field in Snack's colors. The keyboard should not learn from it. */
fun Context.field(hint: String, type: Int, action: Int) = EditText(this).apply {
    this.hint = hint
    inputType = type
    // After the type, as passwords come with a font of their own.
    style(16f, Palette.TEXT)
    setHintTextColor(Palette.MUTED)
    imeOptions = action or EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
    background = rounded(Palette.SURFACE, dp(10).toFloat())
    pad(14, 0, 14, 0)
    minHeight = dp(48)
}

const val ADDRESS_TYPE = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS

object Dialogs {
    fun confirm(context: Context, question: String, action: String, confirmed: () -> Unit): AlertDialog =
        AlertDialog.Builder(context).setMessage(question).setNegativeButton("Cancel", null)
            .setPositiveButton(action) { _, _ -> confirmed() }.show().apply { getButton(AlertDialog.BUTTON_POSITIVE).setTextColor(Palette.DANGER_TEXT) }

    /** A text in full, to select parts of it. */
    fun text(context: Context, title: String, text: String): AlertDialog {
        val label = context.label(16f, Palette.TEXT, text = text).apply { setTextIsSelectable(true); pad(24, 12, 24, 12) }
        return AlertDialog.Builder(context).setTitle(title).setView(ScrollView(context).apply { addView(label) }).setPositiveButton("Close", null).show()
    }
}

/** Asks for a room's address, and stays until the engine has joined it. */
class JoinDialog(context: Context, private val model: AppModel, private val joined: () -> Unit) {
    private val address = context.field("room@rooms.example.org", ADDRESS_TYPE, EditorInfo.IME_ACTION_GO)
    private val save = Switch(context).apply { text = "Join again at every login"; style(14f, Palette.DIM); isChecked = true; minHeight = dp(48) }
    private val error = context.label(13f, Palette.DANGER_TEXT)
    private var asked = false
    private var wasJoining = false
    private val dialog: AlertDialog

    init {
        val content = column(context).apply {
            pad(24, 16, 24, 0)
            addView(address, space(FILL, WRAP))
            addView(save, space(FILL, WRAP).margins(top = dp(8)))
            addView(error, space(FILL, WRAP))
        }
        address.contentDescription = "Room address"
        error.accessibilityLiveRegion = android.view.View.ACCESSIBILITY_LIVE_REGION_POLITE
        dialog = AlertDialog.Builder(context).setTitle("Join a Room").setView(ScrollView(context).apply { addView(content) })
            .setNegativeButton("Cancel", null).setPositiveButton("Join", null).create()
        dialog.setOnDismissListener { model.send("dismiss_join") }
        dialog.window?.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE)
        dialog.show()
        // Set here, or the dialog would close by itself.
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener { join() }
        address.setOnEditorActionListener { _, _, _ -> join(); true }
        address.onChange { update() }
        address.requestFocus()
        update()
    }

    val isShowing get() = dialog.isShowing
    fun dismiss() = dialog.dismiss()

    private val wanted get() = address.text.toString().trim()

    private fun join() {
        if (wanted.isEmpty() || model.session.join.joining) return
        asked = true
        model.send("join", "jid" to wanted, "save" to save.isChecked)
    }

    fun update() {
        val join = model.session.join
        error.showText(join.error)
        dialog.getButton(AlertDialog.BUTTON_POSITIVE)?.apply { text = if (join.joining) "Joining…" else "Join"; isEnabled = !join.joining && wanted.isNotEmpty() }
        // The engine opens the room by itself, also one that is joined already.
        val opened = asked && model.conversation.jid.equals(wanted, ignoreCase = true)
        val ended = asked && wasJoining && !join.joining && join.error == null
        wasJoining = join.joining
        if ((opened || ended) && dialog.isShowing) { dialog.dismiss(); joined() }
    }
}
