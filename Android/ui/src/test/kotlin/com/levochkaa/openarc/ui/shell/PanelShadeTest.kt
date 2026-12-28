package com.levochkaa.openarc.ui.shell

import android.content.Context
import android.graphics.RectF
import android.view.View
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.ui.kit.GlassBackdrop
import com.levochkaa.openarc.ui.kit.GlassStyle
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class PanelShadeTest {
    private val context = ApplicationProvider.getApplicationContext<Context>()
    private val backdrop = GlassBackdrop(context)
    private val bar = BarView(context, backdrop)
    private val panel = Panel(context)

    @Test
    fun `an open page menu turns dark and light with the bar, its texts and its glass alike`() {
        val surface = PanelSurface(context, panel, bar, backdrop, isSearch = false) {}
        bar.onShade = surface::shade
        surface.stand()
        assertEquals(GlassStyle.menuLight, surface.style)

        bar.setDark(true, isAnimated = false)
        assertEquals(true, panel.isDark)
        assertEquals(GlassStyle.menuDark, surface.style)

        bar.setDark(false, isAnimated = false)
        assertEquals(false, panel.isDark)
        assertEquals(GlassStyle.menuLight, surface.style)
    }

    @Test
    fun `search stays dark over any bar`() {
        val surface = PanelSurface(context, panel, bar, backdrop, isSearch = true) {}
        bar.onShade = surface::shade
        surface.stand()
        bar.setDark(true, isAnimated = false)
        assertEquals(GlassStyle.panel, surface.style)
        bar.setDark(false, isAnimated = false)
        assertEquals(GlassStyle.panel, surface.style)
    }

    private class Panel(context: Context) : BarPanel {
        override val view = View(context)
        var isDark: Boolean? = null

        override fun setCapsule(frame: RectF, isBarDark: Boolean) = Unit

        override fun setBarDark(isDark: Boolean) {
            this.isDark = isDark
        }

        override fun setShare(share: Float) = Unit

        override fun dragMovesPanel(x: Float, y: Float, isDownward: Boolean) = true

        override fun onClosed() = Unit
    }
}
