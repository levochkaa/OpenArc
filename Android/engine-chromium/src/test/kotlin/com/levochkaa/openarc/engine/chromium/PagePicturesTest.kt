package com.levochkaa.openarc.engine.chromium

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Rect
import androidx.core.graphics.createBitmap
import androidx.core.graphics.get
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.GraphicsMode

/** Glass has the page under it, and a page nobody looks at through glass is left alone. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class PagePicturesTest {
    private class Copy(val area: Rect, val bitmap: Bitmap, val end: (Boolean) -> Unit)

    private val page = Rect(0, 0, 1000, 2000)
    private val bar = Rect(0, 1700, 1000, 2000)
    private val all = mutableListOf<Copy>()
    private val parts get() = all.filter { it.bitmap.width != 125 }
    private val wholes get() = all.filter { it.bitmap.width == 125 }
    private var news = 0
    private val pictures = PagePictures({ area, bitmap, end -> all += Copy(Rect(area), bitmap, end) }) { news++ }

    @Test
    fun `a page without glass is never copied`() {
        repeat(3) { pictures.pageDrawn() }
        pictures.takeWhole()
        assertTrue(all.isEmpty())
    }

    @Test
    fun `glass gets half the size of its part and a little more at once`() {
        pictures.want(bar, page)
        val copy = parts.single()
        assertEquals(Rect(0, 1600, 1000, 2000), copy.area)
        assertEquals(500 to 200, copy.bitmap.width to copy.bitmap.height)
        assertNull(pictures.part)
        copy.end(true)
        assertSame(copy.bitmap, pictures.part?.bitmap)
        assertEquals(1, news)
    }

    @Test
    fun `a page at rest is copied once, a moving one while glass asks`() {
        pictures.want(bar, page)
        parts.last().end(true)
        pictures.want(bar, page)
        assertEquals(1, parts.size)
        pictures.pageDrawn()
        assertEquals(2, parts.size)
        // The glass has not drawn again, so another would be for nobody.
        parts.last().end(true)
        pictures.pageDrawn()
        assertEquals(2, parts.size)
    }

    @Test
    fun `frames that come during a copy lead to one more`() {
        pictures.want(bar, page)
        repeat(4) { pictures.pageDrawn() }
        assertEquals(1, parts.size)
        parts.last().end(true)
        pictures.want(bar, page)
        assertEquals(2, parts.size)
    }

    @Test
    fun `panes that ask one after another share a picture`() {
        val button = Rect(100, 1800, 200, 1900)
        val panel = Rect(0, 600, 1000, 1000)
        pictures.want(button, page)
        pictures.want(panel, page)
        parts.last().end(true)
        assertEquals(2, parts.size)
        parts.last().end(true)
        assertTrue(pictures.part!!.area.run { contains(button) && contains(panel) })
    }

    @Test
    fun `a wide part is copied smaller`() {
        pictures.want(Rect(-50, -50, 1100, 2100), page)
        assertEquals(page, parts.single().area)
        assertEquals(250 to 500, parts.single().bitmap.width to parts.single().bitmap.height)
    }

    @Test
    fun `a panel finds the whole page there already`() {
        pictures.want(bar, page)
        assertEquals(page, wholes.single().area)
        wholes.single().end(true)
        pictures.takeWhole()
        assertEquals(1, wholes.size)
        pictures.pageDrawn()
        pictures.takeWhole()
        assertEquals(2, wholes.size)
    }

    @Test
    fun `the strip under the clock takes no picture of the rest`() {
        val top = PagePictures({ area, bitmap, end -> all += Copy(Rect(area), bitmap, end) }, isPartOnly = true) { news++ }
        top.want(Rect(0, 0, 1000, 60), page)
        assertEquals(Rect(0, 0, 1000, 160), all.single().area)
    }

    @Test
    fun `a failed copy keeps the last picture`() {
        pictures.want(bar, page)
        parts.last().end(true)
        val first = pictures.part
        pictures.want(bar, page)
        pictures.pageDrawn()
        parts.last().end(false)
        assertSame(first, pictures.part)
        assertEquals(1, news)
    }

    @Test
    fun `a copy of a surface that is gone is dropped`() {
        pictures.want(bar, page)
        pictures.forget()
        all.toList().forEach { it.end(true) }
        assertNull(pictures.part)
        assertNull(pictures.whole)
        assertEquals(0, news)
        pictures.want(bar, page)
        assertEquals(2, parts.size)
    }

    @Test
    fun `a late picture goes on with the page's scrolling`() {
        pictures.scroll = 100
        pictures.want(bar, page)
        // Red above 1800, blue under it.
        parts.single().run {
            Canvas(bitmap).drawColor(Color.RED)
            Canvas(bitmap).drawRect(0f, 100f, 500f, 200f, Paint().apply { color = Color.BLUE })
            end(true)
        }
        pictures.scroll = 140
        val window = createBitmap(1000, 2000)
        pictures.draw(Canvas(window), Paint(), isUnder = false)
        assertEquals(Color.RED, window[500, 1750])
        assertEquals(Color.BLUE, window[500, 1770])
        // What has scrolled in since goes on with the mirror of the end.
        assertEquals(Color.BLUE, window[500, 1990])
    }
}
