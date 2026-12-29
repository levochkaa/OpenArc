package com.levochkaa.openarc.ui.shell

import android.content.Context
import android.view.MotionEvent
import android.view.MotionEvent.PointerCoords
import android.view.MotionEvent.PointerProperties
import android.view.View
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class PageStageTest {
    private val page = Page(ApplicationProvider.getApplicationContext())
    private var pageLeavesFingers = false
    private var scale: Float? = null
    private val stage = PageStage(page.context, page).apply {
        showsPage = true
        pinch = object : PageStage.Pinch {
            override val isFree get() = pageLeavesFingers

            override fun begin(x: Float, y: Float) = true

            override fun move(scale: Float, x: Float, y: Float) {
                this@PageStageTest.scale = scale
            }

            override fun end(isCancelled: Boolean) = Unit
        }
        measure(exactly(1080), exactly(2400))
        layout(0, 0, 1080, 2400)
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
    }

    @Test
    fun `fingers that first went apart are the page's`() {
        pageLeavesFingers = true
        press(300f)
        for (span in listOf(500f, 300f, 100f)) touch(MotionEvent.ACTION_MOVE, span)
        assertNull(scale)
    }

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
