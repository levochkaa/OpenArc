package com.levochkaa.openarc.engine.chromium

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Rect
import android.view.View
import androidx.core.graphics.createBitmap
import androidx.core.graphics.withClip
import androidx.core.graphics.withTranslation
import com.levochkaa.openarc.engine.PageState
import com.levochkaa.openarc.engine.fillStrip
import kotlin.math.roundToInt

/**
 * What a picture of a page needs besides the page's own pixels, as it was when the picture was asked for: [compose] may run
 * on any thread while the page goes on, unless there is a [viewer]. Lengths are pixels of the pages' view, all but [width].
 */
internal class PictureFrame(
    /** The part of the pages' view in the picture, and how wide that is in it. */
    private val source: Rect,
    private val width: Int,
    /** Where Chromium's surface is. */
    private val holder: Rect,
    private val state: PageState,
    /** The height of the strip the page shows behind, and how far down it still has its color. */
    private val strip: Int,
    private val gap: Int,
    /** Where the browser's bar begins, under which the page's color goes on. */
    private val barTop: Int?,
    private val density: Float,
    private val pageTop: Int,
    /** A PDF's, drawn over the surface. */
    private val viewer: View?,
) {
    private val scale = width.toFloat() / source.width()
    val copyWidth = (holder.width() * scale).roundToInt().coerceAtLeast(1)
    val copyHeight = (holder.height() * scale).roundToInt().coerceAtLeast(1)

    /** Takes [picture], the surface's pixels [copyWidth] by [copyHeight], for itself. */
    fun compose(picture: Bitmap): Bitmap {
        val bitmap = createBitmap(width, (source.height() * scale).roundToInt().coerceAtLeast(1))
        val canvas = Canvas(bitmap)
        // The strip above the page is the browser's own, in this color.
        canvas.drawColor(state.statusColor ?: Color.WHITE)
        canvas.drawBitmap(picture, (holder.left - source.left) * scale, (holder.top - source.top) * scale, null)
        picture.recycle()
        // Where the page shows behind the strip, the strip has its color only as far down as on the screen.
        if (strip > 0) canvas.withClip(0f, 0f, width.toFloat(), (gap - source.top) * scale) {
            drawColor(state.statusColor ?: Color.WHITE)
        }
        // The browser draws this color under its bar as well.
        val barTop = barTop?.let { ((it - source.top) * scale).toInt() }
        if (barTop != null && barTop in 1..<bitmap.height) {
            val color = state.edgeColor ?: if (state.endsInFrame) bitmap.mainColorOfLine(barTop - 1) else null
            if (color != null) canvas.withClip(0, barTop, width, bitmap.height) { drawColor(color) }
        }
        viewer?.let { draw(it, bitmap, canvas) }
        if (state.statusColor == null && gap >= strip) {
            bitmap.fillStrip(top = ((gap - source.top) * scale).roundToInt(), depth = (16 * density * scale).roundToInt())
        }
        return bitmap
    }

    private fun draw(viewer: View, bitmap: Bitmap, canvas: Canvas) {
        val end = ((pageTop - source.top + viewer.height) * scale).toInt()
        canvas.withTranslation((holder.left - source.left) * scale, (pageTop - source.top) * scale) {
            scale(scale, scale)
            runCatching { viewer.draw(this) }
        }
        // The viewer ends where the bar begins. What most of its last line has goes on under the bar.
        if (end in 1..<bitmap.height) {
            val color = bitmap.mainColorOfLine(end - 1)
            canvas.withClip(0, end, width, bitmap.height) { drawColor(color) }
        }
    }

    private fun Bitmap.mainColorOfLine(y: Int): Int {
        val line = IntArray(width).also { getPixels(it, 0, width, 0, y, width, 1) }
        return line.toList().groupingBy { it }.eachCount().maxBy { it.value }.key
    }
}
