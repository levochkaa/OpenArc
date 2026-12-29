package com.levochkaa.openarc.ui.shell

import android.content.Context
import android.graphics.RectF
import android.view.MotionEvent
import android.view.View
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.ui.kit.GlassBackdrop
import com.levochkaa.openarc.ui.kit.Spring
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class PanelTouchTest {
    private val context = ApplicationProvider.getApplicationContext<Context>()
    private val backdrop = GlassBackdrop(context)
    private val panel = Panel(context)
    private var barTouches = 0
    private val surface = PanelSurface(context, panel, BarView(context, backdrop), backdrop, isSearch = true) {}.apply {
        barTop = 2000f
        restTop = 800f
        contentHeight = 700
        host = object : PanelSurface.Host {
            override fun released(closes: Boolean, velocity: Float) = Unit

            override fun dragged(y: Float) = Unit

            override fun touchedBar() {
                barTouches++
            }

            override val highest = 0f
        }
        measure(exactly(1080), exactly(2400))
        layout(0, 0, 1080, 2400)
        stand()
    }

    @Test
    fun `an open panel takes its touches, over the bar too`() {
        assertEquals(true, down(900f))
        assertEquals(true, down(2100f))
        assertEquals(1, panel.touches)
        assertEquals(0, barTouches)
    }

    @Test
    fun `a closing panel leaves a touch on the bar to the bar and takes none itself`() {
        surface.close(Spring(0.3f), 0f) {}
        assertEquals(true, down(900f))
        assertEquals(0, barTouches)
        assertEquals(false, down(2100f))
        assertEquals(1, barTouches)
        assertEquals(0, panel.touches)
    }

    @Test
    fun `a panel that flies away with what it found takes no touch`() {
        surface.host = null
        surface.isLeaving = true
        assertEquals(true, down(900f))
        assertEquals(true, down(2100f))
        assertEquals(0, panel.touches)
    }

    /** A finger comes down at [y] of the window. */
    private fun down(y: Float): Boolean {
        val event = MotionEvent.obtain(0, 0, MotionEvent.ACTION_DOWN, 540f, y - surface.translationY, 0)
        return surface.dispatchTouchEvent(event).also { event.recycle() }
    }

    private fun exactly(size: Int) = View.MeasureSpec.makeMeasureSpec(size, View.MeasureSpec.EXACTLY)

    private class Panel(context: Context) : BarPanel {
        var touches = 0
        override val view = object : View(context) {
            override fun dispatchTouchEvent(event: MotionEvent): Boolean {
                if (event.actionMasked == MotionEvent.ACTION_DOWN) touches++
                return true
            }
        }

        override fun setCapsule(frame: RectF, isBarDark: Boolean) = Unit

        override fun setBarDark(isDark: Boolean) = Unit

        override fun setShare(share: Float) = Unit

        override fun dragMovesPanel(x: Float, y: Float, isDownward: Boolean) = true

        override fun onClosed() = Unit
    }
}
