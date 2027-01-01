package com.levochkaa.openarc.engine

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Rect
import androidx.core.graphics.ColorUtils
import androidx.core.graphics.get
import androidx.core.graphics.withClip

/** Relative luminance under which a page counts as dark: where white and black text have the same contrast on it. */
private const val DARK_BELOW = 0.179

fun isDark(color: Int): Boolean = ColorUtils.calculateLuminance(ColorUtils.setAlphaComponent(color, 255)) < DARK_BELOW

/** Whether this part of a picture is dark on the whole; null for an empty part or a picture that cannot be read. */
fun Bitmap.isDark(area: Rect): Boolean? {
    val colors = samples(area) ?: return null
    return colors.sumOf(ColorUtils::calculateLuminance) / colors.size < DARK_BELOW
}

/**
 * Whether a picture of the page under the status bar is dark where the clock and the icons are: the quarters at its ends.
 * Most of them decides, so a line of text that passes does not. Null for a picture that cannot be read.
 */
fun Bitmap.isDarkAtEnds(): Boolean? {
    val quarter = (width / 4).coerceAtLeast(1)
    val ends = listOf(Rect(0, 0, quarter, height), Rect(width - quarter, 0, width, height))
    val colors = ends.flatMap { samples(it) ?: return null }
    return colors.count { ColorUtils.calculateLuminance(it) < DARK_BELOW } > colors.size / 2
}

/** The color most of this part has; null as in [isDark]. */
fun Bitmap.mainColor(area: Rect): Int? = samples(area)?.groupingBy { it }?.eachCount()?.maxByOrNull { it.value }?.key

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

/**
 * Colors the strip above the page in its picture where the page reports no color, as one that runs no scripts: black
 * over a dark page and white over a light one, which is what the browser shows there. The strip ends at [top], and
 * [depth] of the page under it decides.
 */
fun Bitmap.fillStrip(top: Int, depth: Int) {
    if (top <= 0) return
    val isDark = isDark(Rect(0, top, width, top + depth.coerceAtLeast(1))) ?: return
    Canvas(this).withClip(0, 0, width, top) { drawColor(if (isDark) Color.BLACK else Color.WHITE) }
}
