package com.levochkaa.openarc.engine.chromium

import android.graphics.RectF

/**
 * Where the pages of a PDF are, one under another and each as wide as the view, in pixels before zooming. A page whose
 * size nobody asked for yet takes the shape of the first one.
 */
internal class PdfLayout(val count: Int, private val gap: Float) {
    private val sizes = arrayOfNulls<PdfPageSize>(count)
    private val tops = FloatArray(count + 1)
    var width = 0
        private set

    /** With the gap under the last page. */
    val height: Float get() = tops[count]

    fun size(page: Int): PdfPageSize? = sizes[page]

    fun setSize(page: Int, size: PdfPageSize) {
        sizes[page] = size
        place()
    }

    fun setWidth(width: Int) {
        this.width = width
        place()
    }

    private fun place() {
        val usual = sizes.firstOrNull { it != null } ?: PdfPageSize(210, 297)
        var y = 0f
        for (page in 0 until count) {
            tops[page] = y
            val size = sizes[page] ?: usual
            y += width * size.height.toFloat() / size.width.coerceAtLeast(1) + gap
        }
        tops[count] = y
    }

    fun top(page: Int) = tops[page]

    fun bottom(page: Int) = tops[page + 1] - gap

    /** The page at [y], or the one above the gap that is there. */
    fun page(y: Float): Int {
        val found = tops.binarySearch(y, 0, count)
        return (if (found >= 0) found else -found - 2).coerceIn(0, count - 1)
    }

    /** A place that stays under the same line of the text when sizes change: the page and how far down it, 0 to 1. */
    fun anchor(y: Float): Pair<Int, Float> {
        val page = page(y)
        return page to ((y - top(page)) / (bottom(page) - top(page)).coerceAtLeast(1f))
    }

    fun position(anchor: Pair<Int, Float>): Float = anchor.let { (page, part) -> top(page) + part * (bottom(page) - top(page)) }

    fun place(page: Int, into: RectF) = into.set(0f, top(page), width.toFloat(), bottom(page))
}
