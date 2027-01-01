package com.levochkaa.openarc.ui.webapp

import android.os.SystemClock
import android.view.MotionEvent
import android.view.View
import androidx.activity.ComponentActivity
import com.levochkaa.openarc.ui.kit.GlassBackdrop
import com.levochkaa.openarc.ui.shell.EdgeBlur
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner

/** The window is 411 by 80 dp, with a density of 1. */
@RunWith(RobolectricTestRunner::class)
class LinkBarTest {
    private val activity = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()
    private val bar = LinkBar(activity, GlassBackdrop(activity)).apply {
        setAddress("example.com", isInsecure = false)
        setRoom(bottom = 24f, drop = 24f, vanishes = false)
        activity.setContentView(this)
        measure(View.MeasureSpec.makeMeasureSpec(411, View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(80, View.MeasureSpec.EXACTLY))
        layout(0, 0, 411, 80)
    }

    private fun down(x: Float, y: Float) =
        bar.dispatchTouchEvent(MotionEvent.obtain(SystemClock.uptimeMillis(), SystemClock.uptimeMillis(), MotionEvent.ACTION_DOWN, x, y, 0))

    @Test
    fun `the name stands between Close and the menu`() {
        assertEquals(28 to 76, bar.close.left to bar.close.right)
        assertEquals(84 to 327, bar.address.left to bar.address.right)
        assertEquals(335 to 383, bar.more.left to bar.more.right)
    }

    @Test
    fun `scrolling leaves the name, and a tap on it brings the bar back`() {
        var isExpanded = false
        bar.onExpand = { isExpanded = true }
        bar.collapse = 1f
        assertEquals(View.INVISIBLE, bar.close.visibility)
        assertEquals(View.INVISIBLE, bar.more.visibility)
        assertEquals(View.VISIBLE, bar.address.visibility)
        assertEquals("example.com", bar.address.title)
        assertTrue(bar.isClickable && bar.onInterceptTouchEvent(MotionEvent.obtain(0, 0, MotionEvent.ACTION_DOWN, 205f, 50f, 0)))
        bar.performClick()
        assertTrue(isExpanded)
        bar.collapse = 0f
        assertFalse(bar.isClickable)
        assertTrue(bar.close.isEnabled && bar.more.isEnabled)
    }

    @Test
    fun `a bar that vanishes takes the whole blur along`() {
        bar.collapse = 1f
        assertEquals(0f, bar.edgeBlur.translationY)
        bar.setRoom(bottom = 24f, drop = 80f, vanishes = true)
        // The bar is 80 down by then, and the blur begins no higher.
        assertEquals(0f, bar.edgeBlur.y)
        bar.collapse = 0f
        assertEquals(-EdgeBlur.REACH, bar.edgeBlur.y)
    }

    @Test
    fun `between the pieces of glass a finger is on the page`() {
        assertFalse(down(10f, 30f))
        assertTrue(down(50f, 30f))
        assertTrue(down(200f, 30f))
    }
}
