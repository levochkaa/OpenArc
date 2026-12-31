package com.levochkaa.openarc.ui.shell

import android.content.Context
import android.graphics.RectF
import android.os.Looper
import android.view.View
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.ui.kit.GlassBackdrop
import com.levochkaa.openarc.ui.kit.Spring
import java.time.Duration
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowChoreographer

/** Search rises before the keyboard tells its height, and hears of it on the way. */
@RunWith(RobolectricTestRunner::class)
class PanelPaceTest {
    private val context = ApplicationProvider.getApplicationContext<Context>()
    private val backdrop = GlassBackdrop(context)
    private val tops = mutableListOf<Float>()
    private val surface = PanelSurface(context, Panel(context), BarView(context, backdrop), backdrop, isSearch = true) { tops += it.top }

    @Before
    fun setUp() {
        ShadowChoreographer.setPaused(true)
        ShadowChoreographer.setFrameDelay(Duration.ofMillis(16))
        surface.barTop = 2000f
        surface.restTop = 800f
        surface.place { top = 2000f }
    }

    @Test
    fun `the height it rises to already changes nothing on its way`() {
        tops.clear()
        surface.open(Spring(0.3f))
        run(1000)
        val alone = tops.toList()

        surface.place { top = 2000f }
        tops.clear()
        surface.open(Spring(0.3f))
        run(100)
        var hasArrived = false
        surface.open(Spring(0.42f, 0.1f)) { hasArrived = true }
        run(900)
        assertEquals(alone, tops)
        assertTrue(hasArrived)
    }

    @Test
    fun `another height turns it there without a stop`() {
        surface.open(Spring(0.3f))
        run(100)
        val before = tops[tops.size - 2] - tops.last()
        surface.restTop = 700f
        surface.open(Spring(0.42f, 0.1f))
        // The spring's first step is half a frame.
        run(32)
        val after = tops[tops.size - 2] - tops.last()
        assertTrue("$before before, $after after", after > before / 2)
        run(1500)
        assertEquals(700f, tops.last(), 0f)
        assertTrue("goes past its place", tops.min() > 690f)
    }

    private fun run(milliseconds: Long) = shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(milliseconds))

    private class Panel(context: Context) : BarPanel {
        override val view = View(context)

        override fun setCapsule(frame: RectF, isBarDark: Boolean) = Unit

        override fun setBarDark(isDark: Boolean) = Unit

        override fun setShare(share: Float) = Unit

        override fun dragMovesPanel(x: Float, y: Float, isDownward: Boolean) = true

        override fun onClosed() = Unit
    }
}
