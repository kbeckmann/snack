package org.snack.snack.chat

import android.content.Context
import android.text.format.DateFormat
import android.text.format.DateUtils
import java.util.Date

/** Dates and times in the phone's language, time zone and 12 or 24 hour style. */
object Times {
    fun clock(context: Context, ms: Long): String = DateFormat.getTimeFormat(context).format(Date(ms))

    /** "Today", "Yesterday" or the full date. */
    fun day(ms: Long): String =
        if (DateUtils.isToday(ms) || DateUtils.isToday(ms + DateUtils.DAY_IN_MILLIS)) {
            DateUtils.getRelativeTimeSpanString(ms, System.currentTimeMillis(), DateUtils.DAY_IN_MILLIS).toString()
        } else java.text.DateFormat.getDateInstance(java.text.DateFormat.FULL).format(Date(ms))

    /** The time today, the day before that. */
    fun recent(context: Context, ms: Long): String = if (DateUtils.isToday(ms)) clock(context, ms) else DateFormat.getDateFormat(context).format(Date(ms))
}
