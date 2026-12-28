package org.snack.snack.chat

import org.snack.snack.engine.ComposerUpdate

/**
 * The draft in the text field and its number. The engine owns the drafts: it
 * gets every change with a higher number, and only its answers to the latest
 * one are taken back, so that fast typing is never overwritten.
 *
 * This outlives the text field, which the system makes anew at times.
 */
class DraftState {
    var view = 0L; private set
    var text = ""; private set
    var cursor = 0; private set
    private var seq = 0L

    /** From sending until the engine has said what is left of the draft. New
     * letters would be added to the text that was just sent. */
    var waiting = false

    /** What to send to the engine after the user changed something. */
    fun changed(text: String, cursor: Int): Map<String, Any?> {
        this.text = text
        this.cursor = cursor
        return mapOf("view" to view, "seq" to ++seq, "text" to text, "cursor" to cursor)
    }

    /** False if something was typed since; then the update is old. */
    fun apply(update: ComposerUpdate): Boolean {
        // For another conversation it is the draft that belongs there.
        if (update.view == view && update.seq != seq) return false
        view = update.view
        // Numbers go on from the engine's, so that no old one is used twice.
        seq = maxOf(seq, update.seq)
        text = update.text
        cursor = update.cursor.coerceIn(0, text.length)
        waiting = false
        return true
    }

    /** A new engine counts from the start. */
    fun reset() { view = 0; text = ""; cursor = 0; seq = 0; waiting = false }
}
