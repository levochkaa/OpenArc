package com.levochkaa.openarc.ui.shell

import android.graphics.RectF
import com.levochkaa.openarc.ui.kit.lerp
import kotlin.math.max
import kotlin.math.min

/** How the bottom bar stands: its buttons floating over the page on glass, or docked to the window's edge. */
enum class BarStyle(val id: String) {
    FLOATING("floating"),
    DOCKED("docked");

    companion object {
        fun of(id: String): BarStyle = entries.firstOrNull { it.id == id } ?: FLOATING
    }
}

/** Where the floating bar's glass stands, in dp of the bar. */
internal class FloatingBarLayout(
    private val width: Float,
    private val height: Float,
    /** Room at the sides the bar keeps clear of. */
    private val left: Float = 0f,
    private val right: Float = 0f,
) {
    /** All the glass together. */
    val row: RectF
        get() {
            val from = max(MARGIN, left + 8)
            val to = width - max(MARGIN, right + 8)
            val length = min(to - from, MAX_WIDTH)
            val start = from + (to - from - length) / 2
            return RectF(start, TOP, start + length, TOP + SIDE)
        }

    val leading: RectF get() = row.apply { right = left + SIDE }
    val trailing: RectF get() = row.apply { left = right - SIDE }

    /** New Tab's capsule, between two circles. */
    val middle: RectF
        get() = row.apply {
            val from = centerX() - MIDDLE_WIDTH / 2
            set(from, top, from + MIDDLE_WIDTH, bottom)
        }

    /** New Tab pulled out by [share] to both sides, over the place between the circles. */
    fun pulled(share: Float): RectF {
        val row = row
        return middle.toward(RectF(row.left + SIDE + GAP, row.top, row.right - SIDE - GAP, row.bottom), max(share, 0f))
    }

    companion object {
        const val SIDE = 48f
        const val GAP = 8f
        const val TOP = 8f
        const val MARGIN = 28f
        const val MAX_WIDTH = 560f
        const val MIDDLE_WIDTH = 96f

        fun height(bottom: Float, gestures: Float): Float =
            TOP + SIDE + if (BarView.hasButtons(bottom)) bottom + 8 else min(max(max(bottom - 6, 12f), gestures), 24f)
    }
}

internal fun RectF.toward(other: RectF, share: Float): RectF = RectF(
    lerp(left, other.left, share), lerp(top, other.top, share), lerp(right, other.right, share), lerp(bottom, other.bottom, share),
)

internal fun RectF.scaled(by: Float): RectF = RectF(left * by, top * by, right * by, bottom * by)
