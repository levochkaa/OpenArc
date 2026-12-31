package com.levochkaa.openarc.engine

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import androidx.core.graphics.createBitmap
import androidx.core.graphics.get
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
