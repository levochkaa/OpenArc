package com.levochkaa.openarc.engine.chromium

import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Rect
import androidx.core.graphics.createBitmap
import androidx.core.graphics.get
import com.levochkaa.openarc.engine.PageState
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.GraphicsMode

/** A page's picture has the browser's own bands above and below the page's pixels. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class PictureFrameTest {
    private val window = Rect(0, 0, 200, 400)

    private fun frame(state: PageState, holder: Rect = window, strip: Int = 0, gap: Int = holder.top, width: Int = 100) = PictureFrame(
        window, width, holder, state, strip, gap, barTop = 360, density = 1f, pageTop = holder.top + strip, viewer = null,
    )

    private fun PictureFrame.red(): Bitmap = compose(createBitmap(copyWidth, copyHeight).apply { eraseColor(Color.RED) })

    @Test
    fun `the page is between the color of its top and that of its edge`() {
        val state = PageState(themeColor = Color.BLUE, edgeColor = Color.GREEN)
        val picture = frame(state, holder = Rect(0, 40, 200, 400)).red()
        assertEquals(100 to 200, picture.width to picture.height)
        assertEquals(state.statusColor, picture[50, 10])
        assertEquals(Color.RED, picture[50, 30])
        assertEquals(Color.RED, picture[50, 170])
        assertEquals(Color.GREEN, picture[50, 190])
    }

    @Test
    fun `a page that scrolled behind the strip shows there as far as it does on the screen`() {
        val picture = frame(PageState(themeColor = Color.BLUE), strip = 40, gap = 20, width = 200).red()
        assertEquals(Color.BLUE, picture[100, 10])
        assertEquals(Color.RED, picture[100, 30])
    }
}
