package com.levochkaa.openarc.ui.kit

import android.app.Activity
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.view.View
import android.view.View.MeasureSpec
import android.widget.FrameLayout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class GradedBlurTest {
    private val activity = Robolectric.buildActivity(Activity::class.java).setup().get()

    /** White lines on black, a quarter of the whole. */
    private val page = object : View(activity) {
        override fun onDraw(canvas: Canvas) {
            canvas.drawColor(Color.BLACK)
            val white = Paint().apply { color = Color.WHITE }
            for (y in 0 until height step 8) canvas.drawRect(0f, y.toFloat(), width.toFloat(), y + 2f, white)
        }
    }
    private val backdrop = GlassBackdrop(activity).apply { addView(page) }
    private val blur = GradedBlur(activity, backdrop, listOf(GradedBlur.Step(4f, 0f, 0.35f), GradedBlur.Step(18f, 0.5f, 1f)))
    private val root = FrameLayout(activity).apply {
        addView(backdrop)
        addView(blur, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, 256).apply { topMargin = 128 })
    }

    init {
        activity.setContentView(root)
        root.measure(MeasureSpec.makeMeasureSpec(SIZE, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(SIZE, MeasureSpec.EXACTLY))
        root.layout(0, 0, SIZE, SIZE)
    }

    @After
    fun restore() {
        GlassLevel.override = null
    }

    /** How far apart the brightest and the darkest row are around [y], and how bright they are together. */
    private fun Bitmap.rows(y: Int): Pair<Int, Float> {
        val greens = (y until y + 16).map { Color.green(getPixel(SIZE / 2, it)) }
        return greens.max() - greens.min() to greens.average().toFloat()
    }

    @Test
    @Config(sdk = [32])
    fun `it looks the same where the system has no shaders for it`() = `lines are sharp above the blur and gone at its lower edge`()

    @Test
    fun `a wash goes over the blur and comes in where it says`() {
        GlassLevel.override = GlassLevel.BLUR
        blur.wash = GradedBlur.Wash(Color.WHITE, 0.5f, 0.9f)
        val picture = drawnByTheSystem(SIZE) { root.draw(it) }
        assertEquals(255f, picture.rows(364).second, 1f)
        assertTrue(picture.rows(200).second < 90)
    }

    @Test
    fun `lines are sharp above the blur and gone at its lower edge`() {
        for (level in listOf(GlassLevel.BLUR, GlassLevel.PICTURE)) {
            GlassLevel.override = level
            val picture = drawnByTheSystem(SIZE) { root.draw(it) }
            assertEquals("$level", 255, picture.rows(100).first)
            assertEquals("$level", 255, picture.rows(400).first)
            val (spread, average) = picture.rows(360)
            assertTrue("$level $spread", spread < 24)
            assertEquals("$level", 64f, average, 12f)
            assertTrue("$level", picture.rows(140).first > picture.rows(200).first)
        }
    }

    @Test
    fun `a blur that left the window draws nothing`() {
        GlassLevel.override = GlassLevel.BLUR
        blur.translationY = SIZE.toFloat()
        val picture = drawnByTheSystem(SIZE) { root.draw(it) }
        assertEquals(255, picture.rows(360).first)
        blur.translationY = 0f
        assertTrue(drawnByTheSystem(SIZE) { root.draw(it) }.rows(360).first < 24)
    }

    private companion object {
        const val SIZE = 512
    }
}
