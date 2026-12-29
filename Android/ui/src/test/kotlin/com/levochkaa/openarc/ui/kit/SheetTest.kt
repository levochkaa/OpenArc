package com.levochkaa.openarc.ui.kit

import android.content.Context
import android.os.Looper
import android.view.View
import androidx.activity.ComponentActivity
import androidx.core.view.ViewCompat
import java.time.Duration
import kotlinx.coroutines.flow.emptyFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowChoreographer

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w411dp-h914dp")
class SheetTest {
    private val activity = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()
    private val window = WindowView(activity, emptyFlow()).also(activity::setContentView)
    private val list = View(activity)

    @Before
    fun setUp() {
        ShadowChoreographer.setPaused(true)
        ShadowChoreographer.setFrameDelay(Duration.ofMillis(8))
    }

    private class Plain(context: Context, private val list: View) : Screen(context) {
        override fun createView() = list
    }

    private fun idle(milliseconds: Long) = shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(milliseconds))

    /** Where the sheet's card is below its place, frame by frame, until it rests. */
    private fun Sheet.places(): List<Float> = List(200) {
        idle(8)
        getChildAt(1).translationY
    }

    /** A finger pulls the list up by [distance] and lets go at [speed], as a RecyclerView tells its parent. */
    private fun Sheet.flick(distance: Int, speed: Float) {
        onNestedScrollAccepted(list, list, ViewCompat.SCROLL_AXIS_VERTICAL, ViewCompat.TYPE_TOUCH)
        onNestedPreScroll(list, 0, distance, IntArray(2), ViewCompat.TYPE_TOUCH)
        onNestedPreFling(list, 0f, speed)
        onStopNestedScroll(list, ViewCompat.TYPE_TOUCH)
    }

    @Test
    fun `a quick swipe up while the sheet opens leaves it on the bottom edge`() {
        val sheet = Sheet.show(activity, Plain(activity, list))
        idle(100)
        assertTrue("Still on its way", sheet.getChildAt(1).translationY > 50)
        // The finger takes the rest of the way and the flick goes on into the list.
        sheet.flick(distance = 5000, speed = 9000f)
        val places = sheet.places()
        assertTrue("Highest ${places.min()}", places.all { it >= 0f })
        assertEquals(0f, places.last(), 0f)
    }

    @Test
    fun `a flick that catches the sheet midway brings it up without passing its place`() {
        val sheet = Sheet.show(activity, Plain(activity, list))
        idle(250)
        assertTrue("Still on its way", sheet.getChildAt(1).translationY > 50)
        sheet.flick(distance = 20, speed = 9000f)
        val places = sheet.places()
        assertTrue("Highest ${places.min()}", places.all { it >= 0f })
        assertEquals(0f, places.last(), 0f)
    }
}
