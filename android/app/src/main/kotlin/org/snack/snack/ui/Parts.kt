package org.snack.snack.ui

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.text.TextUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.InputMethodManager
import android.widget.Button
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.TextView
import org.snack.snack.engine.EngineButton
import org.snack.snack.engine.Notice

const val FILL = ViewGroup.LayoutParams.MATCH_PARENT
const val WRAP = ViewGroup.LayoutParams.WRAP_CONTENT

/** What the system's bars, the camera and the keyboard take from the screen. */
data class Edges(val left: Int = 0, val top: Int = 0, val right: Int = 0, val bottom: Int = 0)

fun Context.dp(value: Float): Float = value * resources.displayMetrics.density
fun Context.dp(value: Int): Int = Math.round(dp(value.toFloat()))
fun View.dp(value: Int) = context.dp(value)
/** Pixels for a text size, which follows the phone's setting. */
fun Context.sp(value: Float) = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, value, resources.displayMetrics)

val semibold: Typeface = Typeface.create(Typeface.SANS_SERIF, 600, false)

fun View.pad(left: Int = 0, top: Int = 0, right: Int = 0, bottom: Int = 0) = setPadding(dp(left), dp(top), dp(right), dp(bottom))

fun TextView.style(size: Float, color: Int, strong: Boolean = false): TextView = apply {
    setTextSize(TypedValue.COMPLEX_UNIT_SP, size)
    setTextColor(color)
    typeface = if (strong) semibold else Typeface.SANS_SERIF
}

fun TextView.oneLine(): TextView = apply { maxLines = 1; ellipsize = TextUtils.TruncateAt.END }

fun Context.label(size: Float, color: Int, strong: Boolean = false, text: String = ""): TextView = TextView(this).style(size, color, strong).also { it.text = text }

/** Shows a text, or hides the view if there is none. */
fun TextView.showText(new: String?) {
    if (text.toString() != new.orEmpty()) text = new
    show(!new.isNullOrEmpty())
}

fun View.show(shown: Boolean) { val wanted = if (shown) View.VISIBLE else View.GONE; if (visibility != wanted) visibility = wanted }

fun rounded(color: Int, radius: Float) = GradientDrawable().apply { setColor(color); cornerRadius = radius }

/** A surface that shows touches. */
fun touchable(content: Drawable?, radius: Float): Drawable = RippleDrawable(ColorStateList.valueOf(Palette.RIPPLE), content, rounded(-1, radius))

fun column(context: Context) = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
fun row(context: Context) = LinearLayout(context).apply { orientation = LinearLayout.HORIZONTAL; gravity = Gravity.CENTER_VERTICAL }

fun space(width: Int, height: Int, weight: Float = 0f) = LinearLayout.LayoutParams(width, height, weight)

fun LinearLayout.LayoutParams.margins(left: Int = 0, top: Int = 0, right: Int = 0, bottom: Int = 0) = apply { setMargins(left, top, right, bottom) }

fun Context.line(color: Int = Palette.FOOTER) = View(this).apply { setBackgroundColor(color) }

fun Context.button(title: String, color: Int = Palette.STRONG, size: Float = 15f, action: () -> Unit) = Button(this, null, 0).apply {
    text = title
    isAllCaps = false
    gravity = Gravity.CENTER
    style(size, if (color == 0) Palette.ACCENT else Palette.TEXT, true)
    pad(16, 8, 16, 8)
    minHeight = dp(44)
    background = touchable(if (color == 0) null else rounded(color, dp(10).toFloat()), dp(10).toFloat())
    isFocusable = true
    setOnClickListener { action() }
}

fun Context.iconButton(icon: Int, label: String, color: Int = Palette.DIM, action: () -> Unit) = ImageButton(this, null, 0).apply {
    setImageResource(icon)
    imageTintList = ColorStateList.valueOf(color)
    contentDescription = label
    tooltipText = label
    scaleType = android.widget.ImageView.ScaleType.CENTER
    background = RippleDrawable(ColorStateList.valueOf(Palette.RIPPLE), null, null).apply { radius = dp(22) }
    isFocusable = true
    setOnClickListener { action() }
}

fun View.closeKeyboard() {
    context.getSystemService(InputMethodManager::class.java).hideSoftInputFromWindow(windowToken, 0)
    rootView.findFocus()?.clearFocus()
}

fun View.openKeyboard() {
    requestFocus()
    post { context.getSystemService(InputMethodManager::class.java).showSoftInput(this, 0) }
}

/** A round sign with initials, and a dot for the presence if there is one. */
class AvatarView(context: Context, private val size: Int) : View(context) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { textAlign = Paint.Align.CENTER; typeface = semibold }
    private var initials = ""
    private var color = 0
    private var dot = 0

    init { importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO }

    fun show(initials: String, color: Int, dot: Int = 0) {
        if (initials == this.initials && color == this.color && dot == this.dot) return
        this.initials = initials
        this.color = color
        this.dot = dot
        invalidate()
    }

    override fun onMeasure(width: Int, height: Int) = setMeasuredDimension(dp(size), dp(size))

    override fun onDraw(canvas: Canvas) {
        val radius = width / 2f
        draw(canvas, paint, radius, radius, radius, initials, color)
        if (dot == 0) return
        val small = context.dp(5.5f)
        paint.color = Palette.SIDEBAR
        canvas.drawCircle(width - small, height - small, small + context.dp(2f), paint)
        paint.color = dot
        canvas.drawCircle(width - small, height - small, small, paint)
    }

    companion object {
        /** [paint] must center its text. */
        fun draw(canvas: Canvas, paint: Paint, x: Float, y: Float, radius: Float, initials: String, color: Int) {
            paint.color = Palette.avatar(color)
            canvas.drawCircle(x, y, radius, paint)
            paint.color = -1
            paint.textSize = radius * 0.76f
            canvas.drawText(initials, x, y - (paint.ascent() + paint.descent()) / 2, paint)
        }
    }
}

/** A line that needs attention, with the buttons the engine offers. */
class NoticeView(context: Context, notice: Notice, press: (EngineButton) -> Unit) : LinearLayout(context) {
    init {
        orientation = VERTICAL
        pad(14, 10, 14, 10)
        setBackgroundColor(if (notice.danger) Palette.NOTICE_DANGER else Palette.NOTICE)
        addView(context.label(13f, Palette.TEXT, text = notice.text))
        if (notice.buttons.isNotEmpty()) {
            val buttons = row(context)
            for (button in notice.buttons) {
                buttons.addView(context.button(button.title, Palette.RAISED, 13f) { press(button) }, space(WRAP, WRAP).margins(right = dp(8)))
            }
            addView(buttons, space(FILL, WRAP).margins(top = dp(8)))
        }
        accessibilityLiveRegion = ACCESSIBILITY_LIVE_REGION_POLITE
    }
}
