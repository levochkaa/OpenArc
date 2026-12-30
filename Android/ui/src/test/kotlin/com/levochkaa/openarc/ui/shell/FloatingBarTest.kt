package com.levochkaa.openarc.ui.shell

import android.graphics.RectF
import android.os.Looper
import android.os.SystemClock
import android.view.MotionEvent
import android.view.View
import androidx.activity.ComponentActivity
import com.levochkaa.openarc.ui.kit.GlassBackdrop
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
        setAddress("example.com", isInsecure = false, isLoading = false)
        setRoom(bottom = 24f, drop = 24f, vanishes = false)
        activity.setContentView(this)
        measure(exactly(411), exactly(80))
        layout(0, 0, 411, 80)
    }

    @Test
    fun `a style nobody knows is the docked bar`() {
        assertEquals(BarStyle.FLOATING, BarStyle.of("floating"))
        assertEquals(BarStyle.DOCKED, BarStyle.of("docked"))
        assertEquals(BarStyle.DOCKED, BarStyle.of("something"))
    }

    @Test
    fun `the address fills the row between two circles`() {
        assertEquals(RectF(28f, 8f, 76f, 56f), layout.leading)
        assertEquals(RectF(84f, 8f, 327f, 56f), layout.address(0f))
        assertEquals(RectF(335f, 8f, 383f, 56f), layout.trailing)
    }

    @Test
    fun `over the switcher the address narrows to New Tab in the middle`() {
        assertEquals(RectF(157.5f, 8f, 253.5f, 56f), layout.address(1f))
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
    fun `scrolling leaves a pill above the way home, or nothing`() {
        val pill = layout.mini(titleWidth = 92f, bottom = 24f, drop = 0f, vanishes = false)
        assertEquals(120f, pill.width())
        assertEquals(205.5f, pill.centerX())
        assertEquals(80f - 18f, pill.bottom)
        assertTrue(layout.mini(titleWidth = 92f, bottom = 24f, drop = 0f, vanishes = true).top > 80f)
    }

    @Test
    fun `a name longer than the row does not widen the pill past it`() {
        assertEquals(layout.row.width(), layout.mini(titleWidth = 900f, bottom = 24f, drop = 0f, vanishes = false).width())
    }

    @Test
    fun `a touch between the pieces of glass is the page's`() {
        assertFalse(down(80f, 72f))
        assertTrue(down(200f, 32f))
    }

    @Test
    fun `a tap on the name in the pill brings the bar back`() {
        var expanded = 0
        var opened = 0
        bar.onExpand = { expanded++ }
        bar.address.setOnClickListener { opened++ }
        bar.collapse = 1f
        tap(bar.address)
        assertEquals(1, expanded)
        assertEquals(0, opened)
    }

    @Test
    fun `a finger on New Tab opens search, and anywhere else the page menu`() {
        assertEquals(PanelSource.NEW_TAB, bar.sourceAt(350f))
        assertEquals(PanelSource.ADDRESS, bar.sourceAt(200f))
        assertEquals(PanelSource.ADDRESS, bar.sourceAt(40f))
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
        origin.setOut(0f)
        assertEquals(View.VISIBLE, bar.settings.visibility)
    }

    @Test
    fun `the docked bar shows no address and lends no circle`() {
        bar.style = BarStyle.DOCKED
        bar.setSwitcherShare(1f, keepsMaterial = false)
        assertEquals(View.GONE, bar.address.visibility)
        assertEquals(View.GONE, bar.reload.visibility)
        assertNull(bar.sheetOrigin(bar.settings))
    }

    private fun down(x: Float, y: Float): Boolean = send(MotionEvent.ACTION_DOWN, x, y).also { send(MotionEvent.ACTION_CANCEL, x, y) }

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
}
