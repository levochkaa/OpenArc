package com.levochkaa.openarc.ui.shell

import android.graphics.RectF
import android.os.Looper
import android.os.SystemClock
import android.view.MotionEvent
import android.view.View
import androidx.activity.ComponentActivity
import com.levochkaa.openarc.ui.kit.GlassBackdrop
import com.levochkaa.openarc.ui.kit.GlassStyle
import java.time.Duration
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf

/** The window is 411 by 80 dp, with a density of 1. */
@RunWith(RobolectricTestRunner::class)
class FloatingBarTest {
    private val activity = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()
    private val layout = FloatingBarLayout(width = 411f, height = 80f)
    private val bar = BarView(activity, GlassBackdrop(activity)).apply {
        style = BarStyle.FLOATING
        activity.setContentView(this)
        measure(exactly(411), exactly(80))
        layout(0, 0, 411, 80)
    }

    @Test
    fun `a style nobody knows is the floating bar`() {
        assertEquals(BarStyle.FLOATING, BarStyle.of("floating"))
        assertEquals(BarStyle.DOCKED, BarStyle.of("docked"))
        assertEquals(BarStyle.FLOATING, BarStyle.of("buttons"))
    }

    @Test
    fun `New Tab stands in the middle between two circles`() {
        assertEquals(RectF(28f, 8f, 76f, 56f), layout.leading)
        assertEquals(RectF(157.5f, 8f, 253.5f, 56f), layout.middle)
        assertEquals(RectF(335f, 8f, 383f, 56f), layout.trailing)
    }

    @Test
    fun `the light on the glass's edge turns with the bar`() {
        assertEquals(GlassStyle.floatingLight, bar.glassStyle)
        bar.setDark(true, isAnimated = false)
        assertEquals(GlassStyle.floatingDark, bar.glassStyle)
        // The rim a panel wears as it closes meets the same edge.
        assertEquals(GlassStyle.floatingDark.edge, bar.rimColor)
        assertEquals(GlassStyle.floatingDark.outline, bar.rimLine)
        bar.setDark(false, isAnimated = false)
        assertEquals(GlassStyle.floatingLight, bar.glassStyle)
    }

    @Test
    fun `a wide window keeps the row short and in the middle`() {
        val row = FloatingBarLayout(width = 1280f, height = 80f).row
        assertEquals(560f, row.width())
        assertEquals(640f, row.centerX())
    }

    @Test
    fun `the row stands clear of a cutout at the side`() {
        assertEquals(68f, FloatingBarLayout(width = 411f, height = 80f, left = 60f).row.left)
    }

    @Test
    fun `a tap on the strip of a bar scrolled away brings it back`() {
        var expanded = 0
        bar.onExpand = { expanded++ }
        bar.collapse = 1f
        tap(bar)
        assertEquals(1, expanded)
    }

    @Test
    fun `sheets grow out of the circles over the switcher only`() {
        assertNull(bar.sheetOrigin(bar.settings))
        bar.setSwitcherShare(1f, keepsMaterial = false)
        val circle = RectF()
        val origin = bar.sheetOrigin(bar.settings)
        assertNotNull(origin)
        origin!!.frame(circle)
        assertEquals(layout.trailing, circle)
        // The circle and its symbol go along with the sheet, and come back with it.
        origin.setOut(1f)
        assertEquals(View.INVISIBLE, bar.settings.visibility)
        assertEquals(View.VISIBLE, bar.spaces.visibility)
        // While the glass comes back the sheet still draws the symbol.
        origin.setOut(0.1f)
        assertEquals(View.INVISIBLE, bar.settings.visibility)
        origin.setOut(0f)
        assertEquals(View.VISIBLE, bar.settings.visibility)
    }

    @Test
    fun `a circle whose sheet opened under the finger is at rest when it is back`() {
        val origin = bar.sheetOrigin(bar.tabStack)!!
        val circle = RectF()
        val x = layout.leading.centerX()
        val y = layout.leading.centerY()
        send(MotionEvent.ACTION_DOWN, x, y)
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(1))
        origin.frame(circle)
        assertTrue("Held it is larger: $circle", circle.width() > layout.leading.width())
        origin.setOut(1f)
        send(MotionEvent.ACTION_UP, x, y)
        origin.setOut(0f)
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(2))
        origin.frame(circle)
        assertEquals(layout.leading, circle)
    }

    @Test
    fun `the docked bar lends no circle`() {
        bar.style = BarStyle.DOCKED
        bar.setSwitcherShare(1f, keepsMaterial = false)
        assertNull(bar.sheetOrigin(bar.settings))
    }

    private fun tap(view: View) {
        val x = (view.left + view.right) / 2f
        val y = (view.top + view.bottom) / 2f
        send(MotionEvent.ACTION_DOWN, x, y)
        send(MotionEvent.ACTION_UP, x, y)
        shadowOf(Looper.getMainLooper()).idle()
    }

    private fun send(action: Int, x: Float, y: Float): Boolean {
        val now = SystemClock.uptimeMillis()
        val event = MotionEvent.obtain(now, now, action, x, y, 0)
        return bar.dispatchTouchEvent(event).also { event.recycle() }
    }

    private fun exactly(size: Int) = View.MeasureSpec.makeMeasureSpec(size, View.MeasureSpec.EXACTLY)

    @Test
    fun `New Tab pulled out fills the place between the circles`() {
        assertEquals(layout.middle, layout.pulled(0f))
        assertEquals(RectF(84f, 8f, 327f, 56f), layout.pulled(1f))
    }

    @Test
    fun `New Tab opens search pulled far enough or flicked`() {
        assertFalse(SwipeRules.pullOpensSearch(80f, 411f, 0f))
        assertTrue(SwipeRules.pullOpensSearch(130f, 411f, 0f))
        assertTrue(SwipeRules.pullOpensSearch(40f, 411f, 900f))
        assertFalse(SwipeRules.pullOpensSearch(200f, 411f, -500f))
    }
}
