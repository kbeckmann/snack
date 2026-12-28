package org.snack.snack.chat

import android.content.Context
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.Typeface
import android.text.Layout
import android.graphics.text.LineBreaker
import android.text.SpannableString
import android.text.Spanned
import android.text.StaticLayout
import android.text.TextPaint
import android.text.TextUtils
import android.text.style.AbsoluteSizeSpan
import android.text.style.BackgroundColorSpan
import android.text.style.ForegroundColorSpan
import android.text.style.TypefaceSpan
import android.text.style.UnderlineSpan
import org.snack.snack.engine.Row
import org.snack.snack.ui.Palette
import org.snack.snack.ui.dp
import org.snack.snack.ui.semibold
import org.snack.snack.ui.sp
import kotlin.math.ceil
import kotlin.math.max
import kotlin.math.min

/** Fonts and distances for one width and text size, in pixels. */
class Metrics(val context: Context, val width: Int) {
    private fun paint(size: Float, face: Typeface) = TextPaint(Paint.ANTI_ALIAS_FLAG or Paint.SUBPIXEL_TEXT_FLAG).apply {
        density = context.resources.displayMetrics.density
        textSize = context.sp(size)
        typeface = face
        color = Palette.TEXT
    }

    val body = paint(16f, Typeface.SANS_SERIF)
    val name = paint(16f, semibold)
    val small = paint(12f, Typeface.SANS_SERIF)
    val initials = Paint(Paint.ANTI_ALIAS_FLAG).apply { textAlign = Paint.Align.CENTER; typeface = semibold }
    val avatar = context.dp(if (context.resources.configuration.fontScale >= 1.5f) 52 else 40)
    val margin = context.dp(14)
    /** Where the text starts, beside the avatar. */
    val textX = margin + avatar + context.dp(12)
    val textWidth = max(context.dp(40), width - textX - margin)

    fun lineHeight(paint: TextPaint) = paint.getFontMetricsInt(null)

    /** A good guess at a height, without laying out any text. */
    fun estimate(row: Row): Int {
        if (row.kind != Row.Kind.MESSAGE) return lineHeight(small) + context.dp(if (row.kind == Row.Kind.EVENT) 8 else 24)
        var height = context.dp(4)
        if (row.head) height += lineHeight(name) + context.dp(11)
        if (!row.isOnlyImage) {
            // Half as wide as high is about the average letter.
            val letters = max(1, (textWidth / (body.textSize * 0.5f)).toInt())
            val lines = row.text.length / letters + 1 + row.text.count { it == '\n' }
            height += min(lines, RowLayout.LINE_LIMIT) * lineHeight(body)
        }
        for (image in row.images) height += context.dp(6) + RowLayout.fit(image, textWidth, context).second
        if (row.badge != null) height += lineHeight(small) + context.dp(2)
        return height
    }
}

/** A row's laid out texts and where its parts go. */
class RowLayout(val row: Row, private val metrics: Metrics) {
    val height: Int
    var avatarY = 0; private set
    var name: StaticLayout? = null; private set
    var nameY = 0; private set
    var body: StaticLayout? = null; private set
    var bodyY = 0; private set
    /** The button that opens a cut message in full. */
    var more: Rect? = null; private set
    var moreText: StaticLayout? = null; private set
    val images = ArrayList<Rect>()
    var badge: StaticLayout? = null; private set
    var badgeY = 0; private set
    /** The text of a row that is no message. */
    var line: StaticLayout? = null; private set
    var lineX = 0; private set

    init { height = if (row.kind == Row.Kind.MESSAGE) message() else line() }

    private fun dp(value: Int) = metrics.context.dp(value)

    private fun oneLine(text: CharSequence, paint: TextPaint, width: Int): StaticLayout =
        StaticLayout.Builder.obtain(text, 0, text.length, paint, max(1, width)).setMaxLines(1).setEllipsize(TextUtils.TruncateAt.END).setIncludePad(false).build()

    private fun colored(text: String, color: Int) = SpannableString(text).apply { setSpan(ForegroundColorSpan(color), 0, length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE) }

    private fun line(): Int {
        val height = metrics.estimate(row)
        if (row.kind == Row.Kind.OLDER) return height
        val color = when (row.kind) { Row.Kind.NEW -> Palette.DANGER_TEXT; Row.Kind.HISTORY -> Palette.ACCENT; else -> Palette.MUTED }
        val text = if (row.kind == Row.Kind.DAY) Times.day(row.time) else row.text
        val room = if (row.kind == Row.Kind.EVENT) metrics.textWidth else metrics.width - 2 * metrics.margin
        line = oneLine(colored(text, color), metrics.small, room).also {
            lineX = if (row.kind == Row.Kind.EVENT) metrics.textX else (metrics.width - ceil(it.getLineWidth(0)).toInt()) / 2
        }
        return height
    }

    private fun message(): Int {
        val x = metrics.textX
        var y = dp(2)
        if (row.head) {
            y = dp(12)
            avatarY = y + dp(2)
            nameY = y
            val time = "  " + Times.clock(metrics.context, row.time)
            val text = SpannableString(row.from + time)
            fun mark(span: Any) = text.setSpan(span, row.from.length, text.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            mark(ForegroundColorSpan(Palette.MUTED))
            mark(AbsoluteSizeSpan(metrics.small.textSize.toInt()))
            mark(TypefaceSpan(Typeface.SANS_SERIF))
            // The time gives way to a long name, not the other way round.
            name = oneLine(text, metrics.name, metrics.textWidth).also { y += it.height + dp(1) }
        }
        // A message that is only a link to a shown image needs no text.
        if (!row.isOnlyImage) {
            bodyY = y
            val cut = cut(row.text)
            val text = StaticLayout.Builder.obtain(styled(cut), 0, cut.length, metrics.body, metrics.textWidth)
                .setMaxLines(LINE_LIMIT).setEllipsize(TextUtils.TruncateAt.END).setIncludePad(false).setUseLineSpacingFromFallbacks(true)
                .setBreakStrategy(LineBreaker.BREAK_STRATEGY_SIMPLE).setHyphenationFrequency(Layout.HYPHENATION_FREQUENCY_NONE).build()
            body = text
            y += text.height
            val last = text.lineCount - 1
            if (cut.length < row.text.length || (last >= 0 && (text.getEllipsisCount(last) > 0 || text.getLineEnd(last) < cut.length))) {
                moreText = oneLine(colored("Show the whole message", Palette.ACCENT), metrics.small, metrics.textWidth)
                more = Rect(x, y, x + metrics.textWidth, y + max(dp(48), metrics.lineHeight(metrics.small) + dp(12))).also { y = it.bottom }
            }
        }
        for (image in row.images) {
            val (width, height) = fit(image, metrics.textWidth, metrics.context)
            y += dp(6)
            images.add(Rect(x, y, x + width, y + height))
            y += height
        }
        row.badge?.let { text ->
            badgeY = y + dp(2)
            badge = oneLine(colored(text, if (row.failed) Palette.DANGER_TEXT else Palette.MUTED), metrics.small, metrics.textWidth).also { y = badgeY + it.height }
        }
        y += dp(2)
        return if (row.head) max(y, avatarY + metrics.avatar + dp(2)) else y
    }

    private fun styled(text: String): CharSequence {
        if (!row.service && row.links.isEmpty() && row.mentions.isEmpty()) return text
        val styled = SpannableString(text)
        fun mark(span: Row.Span, vararg styles: Any) {
            if (span.end <= text.length) for (style in styles) styled.setSpan(style, span.start, span.end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
        if (row.service) mark(Row.Span(0, text.length), ForegroundColorSpan(Palette.MUTED))
        for (link in row.links) mark(link, ForegroundColorSpan(Palette.ACCENT), UnderlineSpan())
        for (mention in row.mentions) mark(mention, ForegroundColorSpan(Palette.AWAY), BackgroundColorSpan(Palette.MENTION_TEXT))
        return styled
    }

    /** The link at a place in the row. */
    fun link(x: Int, y: Int): String? {
        val text = body ?: return null
        val (inX, inY) = Pair(x - metrics.textX, y - bodyY)
        if (row.links.isEmpty() || inY < 0 || inY >= text.height) return null
        val line = text.getLineForVertical(inY)
        val slack = dp(4)
        if (inX < text.getLineLeft(line) - slack || inX > text.getLineRight(line) + slack) return null
        val character = text.getOffsetForHorizontal(line, inX.toFloat())
        return row.links.firstOrNull { character >= it.start && character <= it.end }?.let(row::link)
    }

    companion object {
        /** Longer messages are cut and open in a view of their own. */
        const val LINE_LIMIT = 60
        /** More letters than that many lines hold, so the rest is not looked at. */
        private const val LETTER_LIMIT = 12_000

        private fun cut(text: String): String {
            if (text.length <= LETTER_LIMIT) return text
            return text.substring(0, if (text[LETTER_LIMIT - 1].isHighSurrogate()) LETTER_LIMIT - 1 else LETTER_LIMIT)
        }

        /** An image's size in the transcript: whole, not enlarged, and never so
         * thin that it cannot be tapped. */
        fun fit(image: Row.Image, available: Int, context: Context): Pair<Int, Int> {
            val least = context.dp(48)
            if (image.width <= 0 || image.height <= 0) return Pair(least, least)
            val scale = min(context.dp(1f), min(min(available, context.dp(340)) / image.width.toFloat(), context.dp(320) / image.height.toFloat()))
            return Pair(max(least, (image.width * scale).toInt()).coerceAtMost(max(least, available)), max(least, (image.height * scale).toInt()))
        }
    }
}
