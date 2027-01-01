package com.levochkaa.openarc.engine.chromium

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Rect
import androidx.core.graphics.createBitmap
import androidx.core.graphics.withScale
import kotlin.math.abs

/**
 * Keeps a small picture of what glass shows of the page. One is taken only for glass that asked since the last, and only
 * once the page drew again, so a page at rest or without glass costs nothing. While one is under way the page goes on.
 *
 * A picture is a frame or two late, so it is drawn as far on as the page has scrolled since. A panel that opens needs
 * more of the page at once than there is: a tiny picture of all of it ([takeWhole]) stands in.
 */
internal class PagePictures(
    private val copy: (area: Rect, bitmap: Bitmap, completion: (Boolean) -> Unit) -> Unit,
    /** No panel opens over this part of the page, so it needs none of the rest. */
    private val isPartOnly: Boolean = false,
    private val onPicture: () -> Unit,
) {
    /** The part of the page a picture shows, and how far that was scrolled. */
    class Picture(val bitmap: Bitmap, val area: Rect, val scroll: Int)

    var part: Picture? = null
        private set
    var whole: Picture? = null
        private set

    /** How far the page is scrolled, in pixels. */
    var scroll = 0

    /** How much farther it will be when what is drawn now shows: the window comes a frame after the page. */
    var ahead = 0

    private val wanted = Rect()

    /** What was asked for before the last picture. One pane may ask before the others do. */
    private val before = Rect()
    private val page = Rect()

    /** The bitmaps before [part] and [whole], no longer on the screen once glass asks again. */
    private var sparePart: Bitmap? = null
    private var spareWhole: Bitmap? = null
    private var isCopying = false
    private var isCopyingWhole = false
    private var isOld = true
    private var isWholeOld = true
    private var round = 0

    fun want(area: Rect, page: Rect) {
        val inside = Rect(area)
        if (!inside.intersect(page)) return
        this.page.set(page)
        wanted.union(inside)
        if (isOld || part?.area?.contains(inside) != true) take()
        if (whole == null && !isPartOnly) takeWhole()
    }

    fun pageDrawn() {
        isOld = true
        isWholeOld = true
        if (!wanted.isEmpty) take()
    }

    /** The page's surface is another. What was being copied is of the old one. */
    fun forget() {
        round++
        isCopying = false
        isCopyingWhole = false
        isOld = true
        isWholeOld = true
        part = null
        whole = null
    }

    private fun take() {
        if (isCopying) return
        val area = Rect(wanted).apply { union(before) }
        // What scrolls in before the next picture.
        area.inset(0, -page.height() / MARGIN)
        // Half the size is the plain average of four pixels; a smaller copy reads pixels here and there, and texts flicker.
        val step = if (area.width() * area.height() > page.width() * page.height() / 2) 4 else 2
        area.set(area.left / step * step, area.top / step * step, up(area.right, step), up(area.bottom, step))
        if (!area.intersect(page)) return
        isCopying = true
        isOld = false
        before.set(wanted)
        wanted.setEmpty()
        take(area, step, sparePart) { bitmap, picture ->
            sparePart = if (picture == null) bitmap else part?.bitmap
            isCopying = false
            if (picture != null) part = picture
            if (!wanted.isEmpty && (isOld || part?.area?.contains(wanted) != true)) take()
            if (picture != null) onPicture()
        }
        sparePart = null
    }

    /** Brings the picture of all of the page up to date, if any glass is there to need it. */
    fun takeWhole() {
        if (isCopyingWhole || whole != null && !isWholeOld || before.isEmpty && wanted.isEmpty) return
        isCopyingWhole = true
        isWholeOld = false
        take(Rect(page), WHOLE_STEP, spareWhole) { bitmap, picture ->
            spareWhole = if (picture == null) bitmap else whole?.bitmap
            isCopyingWhole = false
            val isFirst = whole == null
            if (picture != null) whole = picture
            if (picture != null && isFirst) onPicture()
        }
        spareWhole = null
    }

    private fun take(area: Rect, step: Int, spare: Bitmap?, completion: (Bitmap, Picture?) -> Unit) {
        val width = up(area.width(), step) / step
        val height = up(area.height(), step) / step
        val bitmap = spare?.takeIf { it.width == width && it.height == height } ?: createBitmap(width, height)
        val round = round
        val scroll = scroll
        copy(area, bitmap) { isCopied ->
            if (round == this.round) completion(bitmap, if (isCopied) Picture(bitmap, area, scroll) else null)
        }
    }

    /** Under what is there already when [isUnder], as [paint] then draws. */
    fun draw(canvas: Canvas, paint: Paint, isUnder: Boolean) {
        val pictures = listOfNotNull(part, whole)
        for (picture in if (isUnder) pictures else pictures.reversed()) draw(canvas, picture, paint)
    }

    private val to = Rect()

    private fun draw(canvas: Canvas, picture: Picture, paint: Paint) {
        // By more than a screen the page jumped, or it is another one.
        val moved = (picture.scroll - scroll - ahead).takeIf { abs(it) < page.height() } ?: 0
        to.set(picture.area)
        to.offset(0, moved)
        canvas.drawBitmap(picture.bitmap, null, to, paint)
        // What has scrolled in since is not there yet. Its mirror is, as at the edges of any blur.
        val edge = when {
            moved < 0 && picture.area.bottom == page.bottom -> to.bottom
            moved > 0 && picture.area.top == page.top -> to.top
            else -> return
        }
        canvas.withScale(1f, -1f, 0f, edge.toFloat()) { drawBitmap(picture.bitmap, null, to, paint) }
    }

    private fun up(value: Int, step: Int) = (value + step - 1) / step * step

    private companion object {
        const val WHOLE_STEP = 8

        /** The share of the page's height a flick goes in the time a picture takes. */
        const val MARGIN = 20
    }
}
