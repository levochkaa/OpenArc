package com.levochkaa.openarc.ui.kit

import android.graphics.Color
import androidx.core.graphics.ColorUtils
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** The panels' titles read over the worst page there is: black under light glass, white under dark. */
@RunWith(RobolectricTestRunner::class)
class GlassContrastTest {
    @Test
    fun `titles keep their contrast over a page of the opposite brightness`() {
        check(GlassStyle.menuLight, 0xFF363636.toInt(), Color.BLACK)
        check(GlassStyle.panelLight, 0xFF1C1C1E.toInt(), Color.BLACK)
        // The page is dimmed by a fifth under an open menu.
        check(GlassStyle.menuDark, Color.WHITE, 0xFFCCCCCC.toInt())
    }

    private fun check(style: GlassStyle, title: Int, page: Int) {
        val contrast = ColorUtils.calculateContrast(title, ColorUtils.compositeColors(style.tint, page))
        assertTrue("$contrast over $style", contrast >= 4.5)
    }
}
