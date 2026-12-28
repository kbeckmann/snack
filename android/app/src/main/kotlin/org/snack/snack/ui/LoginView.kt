package org.snack.snack.ui

import android.content.Context
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.inputmethod.EditorInfo
import android.widget.FrameLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.Switch
import org.snack.snack.AppModel
import org.snack.snack.R
import org.snack.snack.engine.Session

class LoginView(context: Context, private val model: AppModel) : ScrollView(context) {
    private val content = column(context)
    private val failure = context.label(15f, Palette.DANGER_TEXT).apply { gravity = Gravity.CENTER }
    private val again = context.button("Start Again") { model.start() }
    private val form = column(context)
    private val address = context.field("name@example.org", ADDRESS_TYPE, EditorInfo.IME_ACTION_NEXT)
    private val password = context.field("Password", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD, EditorInfo.IME_ACTION_GO)
    private val remember = Switch(context).apply { text = "Remember me on this device"; style(14f, Palette.DIM); isChecked = true; minHeight = dp(48) }
    private val error = context.label(14f, Palette.DANGER_TEXT)
    private val progress = row(context)
    private val doing = context.label(15f, Palette.DIM)
    private val cancel = context.button("Cancel", 0) { model.send("cancel_login") }
    private val connect = context.button("Log In", size = 16f) { connect() }
    private val extras = column(context)
    private var shown: Session.Login? = null
    private var filled = false
    private var wasRetype = false

    init {
        isFillViewport = true
        setBackgroundColor(Palette.WINDOW)
        clipToPadding = false
        address.id = R.id.login_address
        remember.id = R.id.login_remember
        address.contentDescription = "Address"
        address.setAutofillHints(View.AUTOFILL_HINT_USERNAME)
        password.setAutofillHints(View.AUTOFILL_HINT_PASSWORD)
        // The system must not write it down when it puts the app away.
        password.isSaveEnabled = false
        password.setOnEditorActionListener { _, _, _ -> connect(); true }
        address.onChange { updateButton() }
        password.onChange { updateButton() }
        error.accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE

        content.gravity = Gravity.CENTER_HORIZONTAL
        content.pad(24, 48, 24, 24)
        val title = context.label(34f, Palette.TEXT, true, "Snack").apply { isAccessibilityHeading = true }
        content.addView(title, space(WRAP, WRAP))
        content.addView(context.label(15f, Palette.MUTED, text = "Log in to your XMPP account"), space(WRAP, WRAP).margins(top = dp(6), bottom = dp(28)))
        content.addView(failure, space(FILL, WRAP).margins(bottom = dp(14)))
        content.addView(again, space(WRAP, WRAP))
        content.addView(form, space(FILL, WRAP))
        progress.addView(ProgressBar(context), space(dp(28), dp(28)).margins(right = dp(12)))
        progress.addView(doing, space(0, WRAP, 1f))
        progress.addView(cancel, space(WRAP, WRAP))
        progress.minimumHeight = dp(50)
        form.addView(address, space(FILL, WRAP))
        form.addView(password, space(FILL, WRAP).margins(top = dp(12)))
        form.addView(remember, space(FILL, WRAP).margins(top = dp(8), bottom = dp(8)))
        form.addView(error, space(FILL, WRAP).margins(bottom = dp(12)))
        form.addView(progress, space(FILL, WRAP))
        form.addView(connect, space(FILL, dp(50)))
        form.addView(extras, space(FILL, WRAP).margins(top = dp(16)))
        addView(content, FrameLayout.LayoutParams(FILL, WRAP, Gravity.CENTER_HORIZONTAL))
        update()
    }

    override fun onMeasure(width: Int, height: Int) {
        // Wide screens get a narrow form.
        val side = maxOf(0, MeasureSpec.getSize(width) - dp(468)) / 2
        val inner = dp(24) + side
        if (content.paddingLeft != inner) content.setPadding(inner, content.paddingTop, inner, content.paddingBottom)
        super.onMeasure(width, height)
    }

    private val busy get() = model.session.phase != Session.Phase.LOGIN || model.session.login.unlocking

    fun update() {
        val session = model.session
        val login = session.login
        failure.showText(model.stopped)
        again.show(model.stopped != null)
        form.show(model.stopped == null)
        // The remembered address, once, and never over what was typed.
        if (session.phase == Session.Phase.LOGIN && !filled && login.jid.isNotEmpty()) {
            filled = true
            if (address.text.isEmpty()) { address.setText(login.jid); remember.isChecked = login.remember }
        }
        if (login.retype && !wasRetype) { password.text.clear(); password.requestFocus() }
        wasRetype = login.retype
        for (part in listOf(address, password, remember)) part.isEnabled = !busy && !login.blocked
        error.showText(login.error)
        progress.show(busy)
        connect.show(!busy)
        doing.showText(when {
            session.phase == Session.Phase.CLOSING -> "Saving…"
            login.unlocking -> "Reading the saved password…"
            else -> "Connecting…"
        })
        cancel.show(session.phase == Session.Phase.CONNECTING && (session.jid.isNotEmpty() || address.text.isNotEmpty()))
        updateButton()
        val wanted = if (busy) login.copy(saved = false) else login
        if (wanted == shown) return
        shown = wanted
        extras.removeAllViews()
        for (message in wanted.messages) extras.addView(context.label(13f, Palette.WARNING, text = message), space(FILL, WRAP).margins(bottom = dp(8)))
        for (button in wanted.buttons) extras.addView(context.button(button.title, 0) { model.press(button) }, space(FILL, WRAP))
        if (wanted.saved) extras.addView(context.button("Forget Saved Login", 0) { model.send("forget_login") }.apply { setTextColor(Palette.DANGER_TEXT) }, space(FILL, WRAP))
    }

    private fun updateButton() {
        val ready = address.text.isNotBlank() && password.text.isNotEmpty() && !model.session.login.blocked
        connect.isEnabled = ready
        connect.alpha = if (ready) 1f else 0.5f
    }

    private fun connect() {
        if (busy || address.text.isBlank() || password.text.isEmpty() || model.session.login.blocked) return
        closeKeyboard()
        model.send("login", "jid" to address.text.toString().trim(), "password" to password.text.toString(), "remember" to remember.isChecked)
    }
}
