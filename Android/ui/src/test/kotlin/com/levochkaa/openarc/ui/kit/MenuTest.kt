package com.levochkaa.openarc.ui.kit

import android.graphics.Canvas
import android.graphics.Color
import android.graphics.RectF
import android.view.View
import android.view.View.MeasureSpec
import android.view.ViewGroup
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.core.graphics.createBitmap
import kotlinx.coroutines.flow.emptyFlow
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
class MenuTest {
    private val activity = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()
    private val window = WindowView(activity, emptyFlow()).also(activity::setContentView)

    init {
        GlassLevel.override = GlassLevel.PICTURE
    }

    @After
    fun restore() {
        GlassLevel.override = null
    }

    @Test
    fun `a menu on a panel shows the panel through and not the page under it`() {
        window.content.addView(View(activity).apply { setBackgroundColor(Color.RED) }, frame())
        window.chrome.addView(View(activity).apply { setBackgroundColor(Color.GREEN) }, frame())
        val color = pane(isDark = false).run {
            // The glass alone: the tint hides most of what is behind.
            style = GlassStyle(Color.TRANSPARENT, solid = Color.BLUE)
            createBitmap(width, height).also { draw(Canvas(it)) }.getPixel(width / 2, 4)
        }
        assertEquals(Integer.toHexString(Color.GREEN), Integer.toHexString(color))
    }

    @Test
    @Config(qualifiers = "night")
    fun `a menu of a light panel is light in a dark system`() = look(isDark = false)

    @Test
    @Config(qualifiers = "notnight")
    fun `a menu of a dark panel is dark in a light system`() = look(isDark = true)

    private fun look(isDark: Boolean) {
        assertEquals(!isDark, activity.isNight)
        val pane = pane(isDark)
        // As when the system switches while the menu is open.
        window.refreshTheme()
        assertEquals(GlassStyle.menu(isDark), pane.style)
        assertEquals(Palette.of(isDark).label, views(pane).filterIsInstance<TextView>().first().currentTextColor)
    }

    private fun pane(isDark: Boolean): GlassView {
        Menus.show(activity, RectF(20f, 20f, 60f, 60f), listOf(MenuItem("Allow")), isDark = isDark)
        window.measure(MeasureSpec.makeMeasureSpec(400, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(600, MeasureSpec.EXACTLY))
        window.layout(0, 0, 400, 600)
        return views(window).filterIsInstance<GlassView>().single().also { assertTrue(it.width > 0) }
    }

    private fun views(view: View): List<View> =
        listOf(view) + if (view is ViewGroup) List(view.childCount) { views(view.getChildAt(it)) }.flatten() else emptyList()
}
