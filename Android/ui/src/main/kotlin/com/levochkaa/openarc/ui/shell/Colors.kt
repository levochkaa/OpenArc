package com.levochkaa.openarc.ui.shell

import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Rect
import androidx.core.graphics.ColorUtils
import androidx.core.graphics.get
import kotlin.math.max

/** Relative luminance under which a page counts as dark: where white and black text have the same contrast on it. */
private const val DARK_BELOW = 0.179

internal fun isDark(color: Int): Boolean = ColorUtils.calculateLuminance(ColorUtils.setAlphaComponent(color, 255)) < DARK_BELOW

internal fun mix(from: Int, to: Int, share: Float): Int = when {
    share <= 0f -> from
    share >= 1f -> to
    else -> Color.argb(
        channel(Color.alpha(from), Color.alpha(to), share), channel(Color.red(from), Color.red(to), share),
        channel(Color.green(from), Color.green(to), share), channel(Color.blue(from), Color.blue(to), share),
    )
}

private fun channel(from: Int, to: Int, share: Float) = (from + (to - from) * share + 0.5f).toInt()

/** Whether this part of a picture is dark on the whole; null for an empty part or a picture that cannot be read. */
internal fun Bitmap.isDark(area: Rect): Boolean? {
    val part = Rect(area)
    if (config == Bitmap.Config.HARDWARE || !part.intersect(0, 0, width, height)) return null
    var sum = 0.0
    var count = 0
    for (row in 0 until SAMPLES) for (column in 0 until SAMPLES) {
        val x = part.left + part.width() * (2 * column + 1) / (2 * SAMPLES)
        val y = part.top + part.height() * (2 * row + 1) / (2 * SAMPLES)
        sum += ColorUtils.calculateLuminance(this[x, y] or (0xFF shl 24))
        count++
    }
    return sum / max(count, 1) < DARK_BELOW
}

/** Whether the clock and the icons, which stand at the sides, need to be light over this strip of the page. */
internal fun Bitmap.isDarkUnderStatusIcons(): Boolean? {
    if (config == Bitmap.Config.HARDWARE || width < 4) return null
    var dark = 0
    var count = 0
    for (y in 0 until height) for (x in 0 until width) {
        if (x >= width / 4 && x < width * 3 / 4) continue
        count++
        if (isDark(this[x, y])) dark++
    }
    return if (count == 0) null else dark * 4 > count
}

private const val SAMPLES = 8
