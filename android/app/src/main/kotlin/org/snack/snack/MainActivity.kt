package org.snack.snack

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.AlertDialog
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsAnimation
import android.view.WindowInsetsController
import android.widget.FrameLayout
import android.widget.Toast
import android.window.BackEvent
import android.window.OnBackAnimationCallback
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher
import org.snack.snack.AppModel.Part
import org.snack.snack.chat.ChatView
import org.snack.snack.chat.MessageActions
import org.snack.snack.engine.Conversation
import org.snack.snack.engine.Row
import org.snack.snack.engine.ScrollTarget
import org.snack.snack.engine.Session
import org.snack.snack.images.ImageViewer
import org.snack.snack.panels.PanelLayout.Place
import org.snack.snack.panels.PanelView
import org.snack.snack.phone.Alerts
import org.snack.snack.phone.StayConnected
import org.snack.snack.ui.*

/** The app's only screen: the login or the three panels, and an image above them. */
class MainActivity : Activity(), AppModel.Screen, MessageActions {
    private val app get() = application as SnackApp
    private val model get() = app.model
    private lateinit var root: FrameLayout
    private var login: LoginView? = null
    private var panels: PanelView? = null
    private var chat: ChatView? = null
    private var sidebar: SidebarView? = null
    private var members: MembersView? = null
    private var viewer: ImageViewer? = null
    private var join: JoinDialog? = null
    private var dialog: AlertDialog? = null

    private var edges = Edges()
    private var keyboard = 0
    /** While the keyboard moves, only the animation says where it is. */
    private var keyboardMoves = false
    private var keyboardStarted = false
    /** The panel to start with, from before the system ended the app. */
    private var startPlace: Place? = null
    private var back: Any? = null

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        if (Build.VERSION.SDK_INT < 35) @Suppress("DEPRECATION") window.setDecorFitsSystemWindows(false)
        root = FrameLayout(this)
        root.setBackgroundColor(Palette.WINDOW)
        root.setOnApplyWindowInsetsListener { _, insets -> applyInsets(insets); WindowInsets.CONSUMED }
        root.setWindowInsetsAnimationCallback(KeyboardMotion())
        setContentView(root)
        model.screen = this
        app.life
        model.start()
        startPlace = state?.getString(PLACE)?.let { name -> Place.entries.firstOrNull { it.name == name } }
        // Only a new process has forgotten what was open.
        if (model.conversation.jid == null) state?.getString(OPEN)?.let(model::openWhenReady)
        if (state == null) open(intent)
        changed(Part.SESSION)
    }

    override fun onNewIntent(new: Intent) {
        super.onNewIntent(new)
        open(new)
    }

    private fun open(intent: Intent) {
        // An old alert's intent comes again when the app is opened from the recent ones.
        if (intent.action != Alerts.OPEN || intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return
        intent.getStringExtra(Alerts.CONVERSATION)?.let(model::openWhenReady)
    }

    override fun onSaveInstanceState(state: Bundle) {
        super.onSaveInstanceState(state)
        panels?.let { state.putString(PLACE, it.place.name) }
        state.putString(OPEN, model.conversation.jid)
    }

    override fun onStart() {
        super.onStart()
        app.life.enteredForeground()
        model.isVisible = true
    }

    override fun onStop() {
        super.onStop()
        model.isVisible = false
        if (!isChangingConfigurations) app.life.enteredBackground()
    }

    override fun onDestroy() {
        super.onDestroy()
        chat?.keepPlace()
        join?.dismiss()
        dialog?.dismiss()
        if (model.screen === this) model.screen = null
    }

    // What to show

    override fun changed(part: Part) {
        when (part) {
            Part.SESSION -> {
                if (model.session.phase == Session.Phase.CONNECTED) showPanels() else showLogin()
                login?.update()
                chat?.headerChanged()
                sidebar?.update()
                join?.update()
            }
            Part.SIDEBAR -> { sidebar?.update(); chat?.headerChanged() }
            Part.CONVERSATION -> {
                panels?.setHasRight(model.conversation.kind == Conversation.Kind.ROOM)
                chat?.conversationChanged()
                members?.update()
                join?.update()
            }
            Part.MEMBERS -> members?.update()
            Part.FIND -> chat?.headerChanged()
        }
        updateBack()
    }

    private fun showLogin() {
        if (login != null) return
        join?.dismiss()
        dialog?.dismiss()
        removeViewer()
        panels?.let(root::removeView)
        panels = null
        chat = null
        sidebar = null
        members = null
        join = null
        model.isCovered = false
        login = LoginView(this, model).also { root.addView(it, 0, FrameLayout.LayoutParams(FILL, FILL)) }
        giveEdges()
    }

    private fun showPanels() {
        if (panels != null) return
        login?.closeKeyboard()
        login?.let(root::removeView)
        login = null
        val toggle: (Place) -> Unit = { place -> panels?.toggle(place) }
        val chat = ChatView(this, model, app.images, this, toggle).also { chat = it }
        val sidebar = SidebarView(this, model) { join = JoinDialog(this, model, ::showChat) }.also { sidebar = it }
        val members = MembersView(this, model).also { members = it }
        panels = PanelView(this, sidebar, chat, members, chat::keepsDrag, { left, center, right ->
            sidebar.setEdges(left)
            chat.setEdges(center)
            members.setEdges(right)
            chat.setPinned(panels?.canOpen(Place.LEFT) == false)
        }) { covered -> model.isCovered = covered; updateBack() }.also {
            it.setHasRight(model.conversation.kind == Conversation.Kind.ROOM)
            // With nothing open yet, a narrow screen starts with the list.
            it.startAt(startPlace ?: if (model.conversation.kind == Conversation.Kind.NONE) Place.LEFT else Place.CENTER)
            startPlace = null
            root.addView(it, 0, FrameLayout.LayoutParams(FILL, FILL))
        }
        giveEdges()
        askToNotify()
    }

    /** Once, when there is something to be told about: first whether to alert,
     * then whether to run for it. */
    private fun askToNotify() {
        val settings = getSharedPreferences("app", MODE_PRIVATE)
        if (Build.VERSION.SDK_INT < 33 || settings.getBoolean(ASKED, false) ||
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) return StayConnected.askToRun(this)
        settings.edit().putBoolean(ASKED, true).apply()
        requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
    }

    override fun onRequestPermissionsResult(code: Int, permissions: Array<out String>, results: IntArray) {
        super.onRequestPermissionsResult(code, permissions, results)
        // Who wants no alerts need not run for them.
        if (results.firstOrNull() == PackageManager.PERMISSION_GRANTED) StayConnected.askToRun(this)
    }

    override fun transcriptChanged() { chat?.transcriptChanged() }
    override fun composerChanged() { chat?.composerChanged() }
    override fun showChat() { panels?.show(Place.CENTER) }
    override fun timesChanged() { chat?.timesChanged(); sidebar?.timesChanged() }

    override fun scrollTo(target: ScrollTarget) {
        chat?.scrollTo(target) ?: target.token?.let { model.send("found", "token" to it, "bottom" to false) }
    }

    // Insets

    private fun applyInsets(insets: WindowInsets) {
        val bars = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
        // The viewer hides the bars; what is below it need not move for that.
        if (viewer == null) edges = Edges(bars.left, bars.top, bars.right, bars.bottom)
        else {
            val hole = insets.getInsets(WindowInsets.Type.displayCutout())
            viewer?.setEdges(Edges(hole.left, hole.top, hole.right, hole.bottom))
        }
        if (!keyboardMoves) keyboard = insets.getInsets(WindowInsets.Type.ime()).bottom
        // Android 11 sometimes announces a movement and never starts it.
        else if (Build.VERSION.SDK_INT == 30 && !keyboardStarted) root.post { if (!keyboardStarted) keyboardStopped() }
        giveEdges()
    }

    private fun keyboardStopped() {
        keyboardMoves = false
        keyboardStarted = false
        keyboard = root.rootWindowInsets?.getInsets(WindowInsets.Type.ime())?.bottom ?: 0
        giveEdges()
    }

    private fun giveEdges() {
        panels?.setEdges(edges)
        chat?.keyboard = keyboard
        login?.setPadding(edges.left, edges.top, edges.right, maxOf(edges.bottom, keyboard))
    }

    private inner class KeyboardMotion : WindowInsetsAnimation.Callback(DISPATCH_MODE_STOP) {
        private fun isKeyboard(animation: WindowInsetsAnimation) = animation.typeMask and WindowInsets.Type.ime() != 0

        override fun onPrepare(animation: WindowInsetsAnimation) { if (isKeyboard(animation)) keyboardMoves = true }

        override fun onStart(animation: WindowInsetsAnimation, bounds: WindowInsetsAnimation.Bounds): WindowInsetsAnimation.Bounds {
            if (isKeyboard(animation)) keyboardStarted = true
            return bounds
        }

        override fun onProgress(insets: WindowInsets, running: List<WindowInsetsAnimation>): WindowInsets {
            if (running.any(::isKeyboard)) {
                keyboard = insets.getInsets(WindowInsets.Type.ime()).bottom
                chat?.keyboard = keyboard
                login?.setPadding(edges.left, edges.top, edges.right, maxOf(edges.bottom, keyboard))
            }
            return insets
        }

        override fun onEnd(animation: WindowInsetsAnimation) { if (isKeyboard(animation)) keyboardStopped() }
    }

    // Back: closes what is on top, then goes from the chat to the list, and
    // from there out of the app.

    private enum class Back { VIEWER, PEOPLE, FIND, LIST }

    private fun backGoes(): Back? {
        val panels = panels ?: return null
        return when {
            viewer != null -> Back.VIEWER
            panels.place == Place.RIGHT -> Back.PEOPLE
            panels.place == Place.CENTER && model.find.open -> Back.FIND
            panels.place == Place.CENTER && panels.canOpen(Place.LEFT) -> Back.LIST
            else -> null
        }
    }

    private fun goBack(): Boolean {
        when (backGoes() ?: return false) {
            Back.VIEWER -> viewer?.close()
            Back.PEOPLE -> panels?.show(Place.CENTER)
            Back.FIND -> model.send("find_close")
            Back.LIST -> panels?.show(Place.LEFT)
        }
        return true
    }

    private fun previewBack(progress: Float) {
        when (backGoes()) {
            Back.VIEWER -> viewer?.preview(progress)
            Back.PEOPLE -> panels?.preview(Place.CENTER, progress)
            Back.LIST -> panels?.preview(Place.LEFT, progress)
            else -> {}
        }
    }

    /** The system shows where back leads only if it knows beforehand who handles it. */
    private fun updateBack() {
        if (Build.VERSION.SDK_INT < 33) return
        val wanted = backGoes() != null
        if (wanted == (back != null)) return
        if (wanted) {
            val callback = if (Build.VERSION.SDK_INT >= 34) object : OnBackAnimationCallback {
                override fun onBackInvoked() { goBack() }
                override fun onBackProgressed(event: BackEvent) = previewBack(event.progress)
                override fun onBackCancelled() { viewer?.preview(0f); panels?.let { it.show(it.place, haptic = false) } }
            } else OnBackInvokedCallback { goBack() }
            onBackInvokedDispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, callback)
            back = callback
        } else {
            onBackInvokedDispatcher.unregisterOnBackInvokedCallback(back as OnBackInvokedCallback)
            back = null
        }
    }

    @Deprecated("Android 13 and newer use updateBack")
    @SuppressLint("GestureBackNavigation") // Only for the versions before that.
    @Suppress("DEPRECATION")
    override fun onBackPressed() { if (!goBack()) super.onBackPressed() }

    // What messages ask for

    override fun openLink(link: String) {
        // Messages come from others: a link may open a page, not another app's
        // private actions.
        val uri = Uri.parse(link).normalizeScheme()
        if (uri.scheme != "http" && uri.scheme != "https") return
        try { startActivity(Intent(Intent.ACTION_VIEW, uri).addCategory(Intent.CATEGORY_BROWSABLE)) }
        catch (_: ActivityNotFoundException) { Toast.makeText(this, "No app can open this link", Toast.LENGTH_SHORT).show() }
    }

    override fun openImage(image: Row.Image) {
        if (viewer != null) return
        root.closeKeyboard()
        viewer = ImageViewer(this, image, app.images, { model.imageMissing(image) }, ::removeViewer).also { root.addView(it, FrameLayout.LayoutParams(FILL, FILL)) }
        panels?.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        window.insetsController?.apply {
            systemBarsBehavior = WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            hide(WindowInsets.Type.systemBars())
        }
        root.requestApplyInsets()
        updateBack()
    }

    private fun removeViewer() {
        val old = viewer ?: return
        viewer = null
        root.removeView(old)
        panels?.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_AUTO
        window.insetsController?.show(WindowInsets.Type.systemBars())
        root.requestApplyInsets()
        updateBack()
    }

    override fun imageMissing(image: Row.Image) = model.imageMissing(image)
    override fun quote(row: Row) { chat?.quote(row.message) }

    override fun openText(row: Row) {
        root.closeKeyboard()
        dialog = Dialogs.text(this, row.from, row.text)
    }

    override fun copy(text: String) {
        getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Snack", text))
        // From version 13 on the system says so itself.
        if (Build.VERSION.SDK_INT < 33) Toast.makeText(this, "Copied", Toast.LENGTH_SHORT).show()
    }

    private companion object {
        const val PLACE = "place"
        const val OPEN = "open"
        const val ASKED = "asked to notify"
    }
}
