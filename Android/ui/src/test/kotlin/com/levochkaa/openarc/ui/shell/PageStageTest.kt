package com.levochkaa.openarc.ui.shell

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Rect
import android.graphics.drawable.ColorDrawable
import android.view.MotionEvent
import android.view.MotionEvent.PointerCoords
import android.view.MotionEvent.PointerProperties
import android.view.View
import androidx.core.graphics.createBitmap
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.engine.PageState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class PageStageTest {
    private val page = Page(ApplicationProvider.getApplicationContext())
    private var pageLeavesFingers = false
    private var scale: Float? = null
    private var prepared = 0
    private val stage = PageStage(page.context, page).apply {
        showsPage = true
        pinch = object : PageStage.Pinch {
            override fun prepare() {
                prepared++
            }

            override val isFree get() = pageLeavesFingers

            override fun begin(x: Float, y: Float) = true

            override fun move(scale: Float, x: Float, y: Float) {
                this@PageStageTest.scale = scale
            }

            override fun end(isCancelled: Boolean) = Unit
        }
    }

    init {
        layOut()
    }

    private fun layOut() {
        stage.measure(exactly(1080), exactly(2400))
        stage.layout(0, 0, 1080, 2400)
    }

    @Test
    fun `the page shows under the clock once it has scrolled there, but not past a pinned header`() {
        stage.setInsets(0, 100, 0, Rect())
        val plain = PageState(themeColor = 1)
        stage.setScroll(plain, 500)
        assertFalse("not before the engine draws it there", stage.isPageUnderClock)
        stage.showsBehindStatus = true
        assertTrue(stage.isPageUnderClock)
        stage.setScroll(plain, 40)
        assertFalse("the band is still behind most of the clock", stage.isPageUnderClock)
        stage.setScroll(PageState(topColor = 1), 500)
        assertFalse(stage.isPageUnderClock)
        stage.setScroll(plain, 500)
        stage.showsPage = false
        assertFalse("a chat or an error has the strip to itself", stage.isPageUnderClock)
    }

    @Test
    fun `a footer's color goes on under the bar and leaves with it, and a PDF's stays`() {
        stage.setFloor(Color.RED, 300, movesWithBar = true)
        val floor = (0 until stage.childCount).map(stage::getChildAt).single { (it.background as? ColorDrawable)?.color == Color.RED }
        stage.setBarRoom(300)
        stage.setFloor(Color.BLUE, 300, movesWithBar = true)
        assertEquals(View.VISIBLE, floor.visibility)
        assertEquals(0f, floor.translationY)
        stage.setBarRoom(60)
        assertEquals(240f, floor.translationY)
        stage.setFloor(Color.BLUE, 300, movesWithBar = false)
        assertEquals(0f, floor.translationY)
        stage.setFloor(null, 300, movesWithBar = true)
        assertEquals(View.GONE, floor.visibility)
    }

    @Test
    fun `a page that uses the fingers itself keeps them to the end`() {
        press(600f)
        for (span in listOf(500f, 400f, 300f, 200f)) touch(MotionEvent.ACTION_MOVE, span)
        assertNull(scale)
        assertEquals(MotionEvent.ACTION_MOVE, page.last)
    }

    @Test
    fun `fingers the page leaves after a moment shrink it from where they are then`() {
        press(600f)
        touch(MotionEvent.ACTION_MOVE, 500f)
        assertNull(scale)
        pageLeavesFingers = true
        touch(MotionEvent.ACTION_MOVE, 400f)
        assertEquals(MotionEvent.ACTION_CANCEL, page.last)
        touch(MotionEvent.ACTION_MOVE, 200f)
        assertEquals(0.5f, scale!!, 0.001f)
        assertEquals("the page's picture is asked for before it is needed", 1, prepared)
    }

    @Test
    fun `fingers that first went apart are the page's`() {
        pageLeavesFingers = true
        press(300f)
        for (span in listOf(500f, 300f, 100f)) touch(MotionEvent.ACTION_MOVE, span)
        assertNull(scale)
    }

    @Test
    fun `a picture stands in for a page not drawn yet, under the status bar`() {
        stage.setInsets(left = 0, top = 100, right = 0, middle = Rect())
        val picture = createBitmap(stage.pageSize.width, stage.pageSize.height).apply { eraseColor(Color.RED) }
        stage.cover(picture, blank = Color.GREEN)
        layOut()
        assertEquals(listOf(Color.RED, Color.RED), draw().run { listOf(getPixel(540, 101), getPixel(540, 2399)) })
        assertNotEquals(Color.RED, draw().getPixel(540, 99))
        stage.cover(null, blank = Color.GREEN)
        assertEquals(Color.GREEN, draw().getPixel(540, 600))
        stage.coverAlpha = 0f
        assertEquals(Color.TRANSPARENT, draw().getPixel(540, 600))
    }

    private fun draw() = createBitmap(1080, 2400).also { stage.draw(Canvas(it)) }

    private fun press(span: Float) {
        touch(MotionEvent.ACTION_DOWN, span, fingers = 1)
        touch(MotionEvent.ACTION_POINTER_DOWN or (1 shl MotionEvent.ACTION_POINTER_INDEX_SHIFT), span)
    }

    private fun touch(action: Int, span: Float, fingers: Int = 2) {
        val ids = Array(fingers) { PointerProperties().apply { id = it } }
        val places = Array(fingers) { index ->
            PointerCoords().apply {
                x = 540f
                y = 1200f + if (index == 0) -span / 2 else span / 2
            }
        }
        val event = MotionEvent.obtain(0, 0, action, fingers, ids, places, 0, 0, 1f, 1f, 0, 0, 0, 0)
        stage.dispatchTouchEvent(event)
        event.recycle()
    }

    private fun exactly(size: Int) = View.MeasureSpec.makeMeasureSpec(size, View.MeasureSpec.EXACTLY)

    private class Page(context: Context) : View(context) {
        var last: Int? = null

        override fun onTouchEvent(event: MotionEvent): Boolean {
            last = event.actionMasked
            return true
        }
    }
}
