package org.snack.snack.ui

/** Snack's colors, the same as in the desktop's src/ui/style.rs. */
object Palette {
    const val WINDOW = 0xFF2E3440.toInt()
    const val PANEL = 0xFF303744.toInt()
    const val SURFACE = 0xFF3B4252.toInt()
    const val RAISED = 0xFF434C5E.toInt()
    const val BORDER = 0xFF4C566A.toInt()
    const val TEXT = 0xFFECEFF4.toInt()
    const val DIM = 0xFFD8DEE9.toInt()
    const val MUTED = 0xFF9AA4B6.toInt()
    const val ACCENT = 0xFF88C0D0.toInt()
    const val STRONG = 0xFF5E81AC.toInt()
    const val DANGER = 0xFFBF616A.toInt()
    /** Red text needs more light than a red surface. */
    const val DANGER_TEXT = 0xFFE08A92.toInt()
    const val WARNING = 0xFFD08770.toInt()
    const val SIDEBAR = 0xFF292E39.toInt()
    const val FOOTER = 0xFF242933.toInt()
    const val SELECTED = 0x595E81AC
    const val MENTION = 0x30D08770
    const val MENTION_TEXT = 0x40D08770
    const val MATCH = 0x21EBCB8B
    const val CURRENT_MATCH = 0x54EBCB8B
    const val ONLINE = 0xFFA3BE8C.toInt()
    const val AWAY = 0xFFEBCB8B.toInt()
    const val NOTICE = 0x4D5E81AC
    const val NOTICE_DANGER = 0x47BF616A
    const val RIPPLE = 0x33D8DEE9

    private val avatars = intArrayOf(0xBF616A, 0xD08770, 0xC9A55A, 0x8FAE76, 0xB48EAD, 0x5E81AC, 0x6FA8B8, 0x81A1C1)
    fun avatar(index: Int) = avatars[Math.floorMod(index, avatars.size)] or 0xFF000000.toInt()
}
