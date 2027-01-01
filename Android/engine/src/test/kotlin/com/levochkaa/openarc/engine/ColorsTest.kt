package com.levochkaa.openarc.engine

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import androidx.core.graphics.createBitmap
import androidx.core.graphics.get
import androidx.core.graphics.set
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ColorsTest {
    /** A page of [color] under a strip of [STRIP] pixels, as an engine draws them. */
    private fun picture(strip: Int, color: Int): Bitmap = createBitmap(40, 80).also {
        val canvas = Canvas(it)
        canvas.drawColor(strip)
        canvas.clipRect(0, STRIP, 40, 80)
        canvas.drawColor(color)
    }

    @Test
    fun `the clock's page is dark by most of what lies at its ends`() {
        fun strip(vararg parts: Pair<IntRange, Int>) = createBitmap(32, 4).also {
            val canvas = Canvas(it)
            canvas.drawColor(Color.WHITE)
            for ((columns, color) in parts) for (x in columns) for (y in 0 until 4) it[x, y] = color
        }
        assertEquals(false, strip().isDarkAtEnds())
        assertEquals("a photo in the middle", false, strip(8..23 to Color.BLACK).isDarkAtEnds())
        assertEquals("a line of text", false, strip(0..2 to Color.BLACK).isDarkAtEnds())
        assertEquals(true, strip(0..7 to Color.BLACK, 24..31 to Color.BLACK).isDarkAtEnds())
    }

    @Test
    fun `the strip above a page that reports no color is dark over a dark page`() {
        val dark = Color.rgb(14, 14, 14)
        val picture = picture(Color.WHITE, dark)
        picture.fillStrip(STRIP, 8)
        assertEquals(Color.BLACK, picture[20, 0])
        assertEquals(Color.BLACK, picture[20, STRIP - 1])
        assertEquals("the page itself stays", dark, picture[20, STRIP])
    }

    @Test
    fun `the strip is white over a light page`() {
        val picture = picture(Color.GREEN, Color.rgb(250, 250, 250))
        picture.fillStrip(STRIP, 8)
        assertEquals(Color.WHITE, picture[20, 0])
    }

    @Test
    fun `a page up to the top has no strip`() {
        val picture = picture(Color.GREEN, Color.BLACK)
        picture.fillStrip(0, 8)
        assertEquals(Color.GREEN, picture[20, 0])
    }

    private companion object {
        const val STRIP = 10
    }
}
