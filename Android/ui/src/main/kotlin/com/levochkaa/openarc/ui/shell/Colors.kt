package com.levochkaa.openarc.ui.shell

import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Rect
import androidx.core.graphics.ColorUtils
import androidx.core.graphics.get
import com.levochkaa.openarc.ui.kit.GlassStyle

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

/** The fill turns to [other]'s. The rest stays: a changed blur makes the glass's effect again, and who draws a rim mixes it. */
internal fun GlassStyle.toward(other: GlassStyle, share: Float): GlassStyle = copy(
    tint = mix(tint, other.tint, share), bottomTint = mix(bottomTint, other.bottomTint, share), solid = mix(solid, other.solid, share),
)

private fun channel(from: Int, to: Int, share: Float) = (from + (to - from) * share + 0.5f).toInt()

/** Whether this part of a picture is dark on the whole; null for an empty part or a picture that cannot be read. */
internal fun Bitmap.isDark(area: Rect): Boolean? {
    val colors = samples(area) ?: return null
    return colors.sumOf(ColorUtils::calculateLuminance) / colors.size < DARK_BELOW
}

/** The color most of this part has; null as in [isDark]. */
internal fun Bitmap.mainColor(area: Rect): Int? = samples(area)?.groupingBy { it }?.eachCount()?.maxByOrNull { it.value }?.key

private fun Bitmap.samples(area: Rect): List<Int>? {
    val part = Rect(area)
    if (config == Bitmap.Config.HARDWARE || !part.intersect(0, 0, width, height)) return null
    return List(SAMPLES * SAMPLES) {
        val x = part.left + part.width() * (2 * (it % SAMPLES) + 1) / (2 * SAMPLES)
        val y = part.top + part.height() * (2 * (it / SAMPLES) + 1) / (2 * SAMPLES)
        this[x, y] or (0xFF shl 24)
    }
}

private const val SAMPLES = 8
