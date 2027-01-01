package com.levochkaa.openarc.ui.kit

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.RectF
import android.os.Looper
import android.view.MotionEvent
import android.view.View
import androidx.activity.ComponentActivity
import androidx.core.view.ViewCompat
import java.time.Duration
import kotlin.math.abs
import kotlinx.coroutines.flow.emptyFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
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

    @Test
    fun `a closing sheet does not linger as a strip on the bottom edge`() {
        var closed = 0
        val sheet = Sheet.show(activity, Plain(activity, list), onDismiss = { closed++ })
        idle(2000)
        val card = sheet.getChildAt(1)
        sheet.dismiss { closed++ }
        // How much of the sheet is still in the window, frame by frame, until it is gone.
        val strips = generateSequence {
            idle(8)
            if (sheet.parent == null) null else sheet.height - card.top - card.translationY
        }.take(200).toList()
        val thin = strips.filter { it < 16 * activity.resources.displayMetrics.density }
        assertTrue("The last strips: $thin", thin.size <= 3)
        assertTrue("Left the window: $thin", thin.all { it > 0 })
        idle(1000)
        assertEquals("Each callback runs once", 2, closed)
        assertFalse(window.hasOverlays)
    }

    @Test
    fun `a sheet dismissed before it is up does not come back`() {
        var closed = 0
        val sheet = Sheet.show(activity, Plain(activity, list), onDismiss = { closed++ })
        sheet.dismiss()
        idle(2000)
        assertEquals(1, closed)
        assertFalse(window.hasOverlays)
    }

    private class Listed(context: Context) : Screen(context) {
        override val actions = listOf(BarAction("Clear", "trash", isLeading = true) {})
        override fun createView() = View(context)
    }

    /** The middle of the button TalkBack calls [label], across the window. */
    private fun Sheet.middle(label: String): Float {
        val found = ArrayList<View>()
        findViewsWithText(found, label, View.FIND_VIEWS_WITH_CONTENT_DESCRIPTION)
        val place = IntArray(2).also(found.single()::getLocationInWindow)
        return place[0] + found.single().width / 2f
    }

    @Test
    fun `a leading button stands across from Close and gives its place to Back`() {
        val sheet = Sheet.show(activity, Listed(activity))
        idle(2000)
        val middle = sheet.width / 2f
        assertTrue(sheet.middle("Clear") < middle)
        assertTrue(sheet.middle("Close") > middle)
        sheet.push(Listed(activity))
        idle(2000)
        assertTrue(sheet.middle("Back") < middle)
        assertTrue(sheet.middle("Clear") > middle)
    }

    /** A circle at the lower right that notes how much of its glass the sheet has. */
    private class Circle : SheetOrigin {
        val place = RectF(335f, 854f, 383f, 902f)
        var glass = 0f
        override val isReady = true
        override val color = Color.DKGRAY
        override fun frame(into: RectF) = into.set(place)
        override fun drawGlyph(canvas: Canvas) = Unit
        override fun setOut(share: Float) {
            glass = share
        }
    }

    @Test
    fun `a sheet fades at its circle only and keeps the symbol whole`() {
        val circle = Circle()
        val sheet = Sheet.show(activity, Plain(activity, list), origin = circle)
        idle(2000)
        assertEquals(1f, circle.glass, 0f)
        val card = sheet.getChildAt(1)
        val glyph = sheet.getChildAt(2)
        assertEquals(View.GONE, glyph.visibility)
        sheet.dismiss()
        var faded = 0
        while (sheet.parent != null) {
            idle(8)
            if (sheet.parent == null || card.alpha >= 1f) continue
            faded++
            val middle = card.left + card.translationX + card.width * card.scaleX / 2
            assertTrue("Faded ${circle.place.centerX() - middle} away", abs(circle.place.centerX() - middle) < 4f)
            assertTrue("Faded ${card.width * card.scaleX} wide", card.width * card.scaleX < circle.place.width() + 8)
            assertEquals(View.VISIBLE, glyph.visibility)
            assertEquals(1f, glyph.alpha, 0f)
        }
        assertTrue("Faded over $faded frames", faded > 3)
        assertEquals("The bar has its symbol again", 0f, circle.glass, 0f)
    }

    /** A finger comes down at [y] of the window; false where what is under the sheet gets it. */
    private fun sheetTakesTouch(y: Float): Boolean {
        val event = MotionEvent.obtain(0, 0, MotionEvent.ACTION_DOWN, window.width / 2f, y, 0)
        return window.dispatchTouchEvent(event).also { event.recycle() }
    }

    @Test
    fun `a sheet on its way out lets the finger through, all but the second tap of a double tap`() {
        val sheet = Sheet.show(activity, Plain(activity, list), origin = Circle())
        idle(2000)
        assertTrue(sheetTakesTouch(y = 200f))
        sheet.dismiss()
        idle(100)
        assertTrue("The second tap", sheetTakesTouch(y = 210f))
        assertFalse("Elsewhere", sheetTakesTouch(y = 600f))
        idle(160)
        assertNotNull("Still to be seen", sheet.parent)
        assertFalse("In the same place, but later", sheetTakesTouch(y = 600f))
    }

    @Test
    fun `a sheet opens at once over one that is still closing`() {
        var closed = 0
        val first = Sheet.show(activity, Plain(activity, list), origin = Circle(), onDismiss = { closed++ })
        idle(2000)
        first.dismiss { closed++ }
        idle(100)
        val second = Sheet.show(activity, Listed(activity))
        assertNull(first.parent)
        assertEquals(2, closed)
        idle(2000)
        assertNotNull(second.parent)
        assertEquals("Each callback runs once", 2, closed)
    }

    @Test
    fun `Back on a page that still comes in takes it from where it is`() {
        val sheet = Sheet.show(activity, Listed(activity))
        idle(2000)
        val page = Listed(activity)
        sheet.push(page)
        idle(100)
        val container = page.view.parent as View
        val reached = container.translationX
        assertTrue("On its way: $reached", reached > 20f && reached < sheet.width - 20f)
        sheet.pop()
        assertEquals(reached, container.translationX, 0f)
        idle(16)
        assertTrue(container.translationX > reached)
        idle(2000)
        assertNull("Gone with its page", container.parent)
    }
}
