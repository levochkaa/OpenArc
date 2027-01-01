package com.levochkaa.openarc.ui.kit

import android.app.Activity
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.view.View
import android.view.View.MeasureSpec
import android.widget.FrameLayout
import androidx.core.graphics.createBitmap
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.GraphicsMode
import kotlin.math.abs

/** What glass keeps from frame to frame must not show: a used pane draws like a new one. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class GlassPictureTest {
    private val activity = Robolectric.buildActivity(Activity::class.java).setup().get()
    private val page = View(activity)
    private val backdrop = GlassBackdrop(activity).apply { addView(page) }
    private val root = FrameLayout(activity).apply { addView(backdrop) }

    private var direction = GradientDrawable.Orientation.TL_BR

    init {
        GlassLevel.override = GlassLevel.PICTURE
        activity.setContentView(root)
    }

    @After
    fun restore() {
        GlassLevel.override = null
        GlassLevel.hasEffects = true
    }

    private fun pane() = GlassView(activity).also {
        it.backdrop = backdrop
        root.addView(it, FrameLayout.LayoutParams(1, 1))
    }

    private fun GlassView.picture(width: Int, height: Int, style: GlassStyle, vararg colors: Int): Bitmap {
        this.style = style
        page.background = GradientDrawable(direction, colors)
        layoutParams = FrameLayout.LayoutParams(width, height)
        root.measure(MeasureSpec.makeMeasureSpec(400, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(600, MeasureSpec.EXACTLY))
        root.layout(0, 0, 400, 600)
        return createBitmap(width, height).also { draw(Canvas(it)) }
    }

    @Test
    fun `a pane shows what is right behind it`() {
        direction = GradientDrawable.Orientation.TOP_BOTTOM
        val clear = GlassStyle(Color.TRANSPARENT, solid = Color.RED, blur = 8f)
        val pane = pane()
        repeat(2) {
            val picture = pane.picture(300, 200, clear, Color.BLACK, Color.WHITE)
            for (y in listOf(50, 100, 150)) assertEquals(255f * y / 600, Color.green(picture.getPixel(150, y)).toFloat(), 4f)
        }
    }

    @Test
    fun `a pane that cannot sharpen what is behind it stays until near the end and then fades`() {
        for (level in listOf(GlassLevel.PICTURE, GlassLevel.SOLID)) {
            GlassLevel.override = level
            val pane = pane()
            val alphas = listOf(0f, 0.8f, 0.9375f, 1f).map {
                pane.clarity = it
                val style = GlassStyle(Color.BLACK, solid = Color.BLACK)
                Color.alpha(pane.picture(300, 200, style, Color.WHITE, Color.WHITE).getPixel(150, 100))
            }
            assertEquals("$level", listOf(255, 255, 0), listOf(alphas[0], alphas[1], alphas[3]))
            assertTrue("$level ${alphas[2]}", alphas[2] in 100..220)
        }
    }

    @Test
    fun `glass to read on darkens a page and keeps its color`() {
        val pane = pane()
        fun over(color: Int) = pane.picture(300, 200, GlassStyle.reading, color, color).getPixel(150, 100)
        assertEquals(87f, Color.red(over(Color.WHITE)).toFloat(), 3f)
        assertTrue(Color.red(over(Color.BLACK)) < 45)
        val red = over(Color.RED)
        assertTrue(Color.red(red) > 130 && Color.green(red) < 45)
        // The next style on the same pane is without it.
        assertEquals(Color.WHITE, pane.picture(300, 200, GlassStyle(Color.TRANSPARENT, solid = Color.RED), Color.WHITE, Color.WHITE).getPixel(150, 100))
    }

    @Test
    fun `a pane used before draws like a new one`() {
        val used = pane()
        val frames = listOf<(GlassView) -> Bitmap>(
            { it.picture(300, 200, GlassStyle.barLight, Color.RED, Color.BLUE) },
            { it.picture(300, 200, GlassStyle.barLight, Color.GREEN, Color.BLACK) },
            { it.picture(300, 120, GlassStyle.barLight, Color.GREEN, Color.BLACK) },
            { it.picture(200, 300, GlassStyle.barLight.copy(bottomTint = 0x20FF0000), Color.GREEN, Color.BLACK) },
            { it.picture(200, 300, GlassStyle.floatingLight, Color.GREEN, Color.BLACK) },
            { it.picture(300, 200, GlassStyle.barLight, Color.RED, Color.BLUE) },
        )
        val drawn = frames.map { it(used) }
        for ((index, frame) in frames.withIndex()) {
            val new = pane()
            assertTrue("frame $index", frame(new).sameAs(drawn[index]))
            root.removeView(new)
        }
        assertFalse(drawn[0].sameAs(drawn[1]))
        assertTrue(drawn[0].sameAs(drawn[5]))
    }

    @Test
    fun `floating glass shows on a page of its own color, light or dark`() {
        fun edge(style: GlassStyle, page: Int): Int {
            val picture = pane().picture(300, 100, style, page, page)
            return (0..3).maxOf { abs(Color.red(picture.getPixel(150, it)) - Color.red(page)) }
        }
        assertTrue(edge(GlassStyle.floatingLight, Color.WHITE) >= 24)
        assertTrue(edge(GlassStyle.floatingDark, Color.BLACK) in 24..90)
    }

    @Test
    fun `without glass effects a pane loses the light on its edge and keeps its blur`() {
        val pane = pane()
        fun picture() = pane.picture(300, 100, GlassStyle.floatingLight, Color.BLACK, Color.WHITE)
        val lit = picture()
        GlassLevel.hasEffects = false
        val plain = picture()
        assertTrue((0..3).maxOf { Color.red(lit.getPixel(20, it)) } > (0..3).maxOf { Color.red(plain.getPixel(20, it)) })
        assertEquals(lit.getPixel(150, 50), plain.getPixel(150, 50))
        GlassLevel.override = null
        assertEquals(maxOf(GlassLevel.best, GlassLevel.BLUR), GlassLevel.current)
    }
}
