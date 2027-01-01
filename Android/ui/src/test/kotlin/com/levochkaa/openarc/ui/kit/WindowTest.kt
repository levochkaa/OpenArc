package com.levochkaa.openarc.ui.kit

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RenderNode
import android.view.View
import android.widget.FrameLayout
import androidx.activity.ComponentActivity
import androidx.core.graphics.Insets
import androidx.core.graphics.createBitmap
import com.levochkaa.openarc.engine.PageLayer
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.settings.AppLanguage
import kotlinx.coroutines.flow.emptyFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
class WindowTest {
    private val bars = Insets.of(0, 40, 0, 20)

    @Test
    fun onlyAPhoneThatUnfoldsLikeAPassportHasARail() {
        assertTrue(isPassportShaped(840f, 600f))
        assertFalse("A square one", isPassportShaped(820f, 740f))
        assertFalse("On its side", isPassportShaped(600f, 840f))
        assertFalse("As large as a tablet", isPassportShaped(1120f, 820f))
        assertFalse("Folded", isPassportShaped(840f, 380f))
    }

    @Test
    fun cardsAndMenusKeepToOneSideOfAFold() {
        val flat = WindowEdges(bars)
        assertEquals(Rect(0, 40, 700, 780), flat.middle(700, 800))
        assertEquals(700, flat.columnEnd(700))
        assertEquals(0f, flat.columnShift(700), 0f)

        val book = flat.copy(fold = Rect(350, 0, 350, 800))
        assertEquals(Rect(0, 40, 350, 780), book.middle(700, 800))
        assertEquals(Rect(350, 40, 700, 780), book.side(600f, 10f, 700, 800))
        assertEquals(350, book.columnEnd(700))
        assertEquals(-175f, book.columnShift(700), 0f)

        val table = flat.copy(fold = Rect(0, 400, 700, 400))
        assertEquals(Rect(0, 400, 700, 780), table.middle(700, 800))
        assertEquals(Rect(0, 40, 700, 400), table.side(10f, 100f, 700, 800))
        // The keyboard lies on the lower half.
        assertEquals(Rect(0, 40, 700, 400), table.copy(keyboard = 300).middle(700, 800))
    }

    @Test
    @Config(sdk = [29, 32])
    fun aDarkScreenSpeaksTheAppsLanguage() {
        val activity = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()
        AppLanguage.force(activity, "ru")
        val dark = activity.withNight(true)
        assertEquals(activity.getString(R.string.oa_cancel), dark.getString(R.string.oa_cancel))
        assertTrue(dark.isNight)
        AppLanguage.force(activity, "de")
        assertEquals("Abbrechen", dark.getString(R.string.oa_cancel))
        AppLanguage.force(activity, "")
    }

    @Test
    fun aButtonsLabelKeepsItsColorInANewTheme() {
        val activity = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()
        val label = activity.text(TextStyle.BODY)
        val button = FrameLayout(activity).apply {
            addView(label)
            themed { label.setTextColor(it.blue) }
        }
        button.refreshTheme()
        assertEquals(Palette.of(activity).blue, label.currentTextColor)
    }

    @Test
    fun aFileNameBreaksAfterItsMarks() = assertEquals("a-\u200Bb_\u200Bc.\u200Bzip", breakable("a-b_c.zip"))

    @Test
    @Config(sdk = [33])
    fun thePagesLayerIsPlacedOnceInAFrame() {
        val activity = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()
        val window = WindowView(activity, emptyFlow()).also(activity::setContentView)
        val layer = object : PageLayer {
            override val view = FrameLayout(activity)
            override val hole = View(activity).also(view::addView)
            override var onPicture = {}
            var placed = 0

            override fun want(area: Rect) = Unit
            override fun draw(canvas: Canvas, paint: Paint) = Unit
            override fun place(canvas: Canvas) {
                placed++
            }
        }
        window.content.addView(FrameLayout(activity).apply { addView(layer.view) })
        window.chrome.addView(GlassView(activity).apply { backdrop = window.content })
        window.pageLayer = layer
        window.measure(exactly(400), exactly(800))
        window.layout(0, 0, 400, 800)

        window.draw(RenderNode("frame").apply { setPosition(0, 0, 400, 800) }.beginRecording())
        assertEquals("Glass draws the page again, and not its layer", 1, layer.placed)
        window.draw(Canvas(createBitmap(400, 800)))
        assertEquals("A picture of the window has no layers", 1, layer.placed)
        layer.view.visibility = View.INVISIBLE
        window.draw(RenderNode("frame").apply { setPosition(0, 0, 400, 800) }.beginRecording())
        assertEquals(1, layer.placed)
    }

    private fun exactly(size: Int) = View.MeasureSpec.makeMeasureSpec(size, View.MeasureSpec.EXACTLY)
}
