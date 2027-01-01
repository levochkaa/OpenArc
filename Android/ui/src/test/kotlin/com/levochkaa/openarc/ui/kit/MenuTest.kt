package com.levochkaa.openarc.ui.kit

import android.graphics.Canvas
import android.graphics.Color
import android.graphics.RectF
import android.util.Size
import android.view.View
import android.view.View.MeasureSpec
import android.view.ViewGroup
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.core.graphics.createBitmap
import java.time.Duration
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.flow.emptyFlow
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowChoreographer
import org.robolectric.shadows.ShadowLooper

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

    @Test
    fun `a menu on its way out no longer covers the page`() {
        val close = Menus.show(activity, RectF(20f, 20f, 60f, 60f), listOf(MenuItem("Open in New Tab")))
        ShadowLooper.idleMainLooper(100, TimeUnit.MILLISECONDS)
        assertTrue(window.isCovered)
        close()
        assertTrue("it is still on the screen", window.hasOverlays)
        assertFalse(window.isCovered)
    }

    @Test
    fun `a link's page has the window's size in a card nearly as wide`() {
        val page = View(activity)
        val preview = MenuPreview(page, "Open Link", Size(400, 800), onClick = {}, onGone = {})
        Menus.show(activity, RectF(20f, 20f, 60f, 60f), listOf(MenuItem("Open in New Tab")), preview = preview)
        layOut()
        val card = page.parent as View
        assertTrue(card.width in 320..399)
        assertEquals(Size(400, 800), Size(page.width, page.height))
        assertEquals(card.width.toFloat(), page.width * page.scaleX, 0.01f)
        assertTrue("no gap under it", page.height * page.scaleY >= card.height)
        assertTrue(preview.isWhole)
    }

    @Test
    fun `a link's page that becomes a tab is off the menu before the menu is gone`() {
        val preview = MenuPreview(View(activity), "Open Link", Size(400, 800), onClick = {}, onGone = {})
        val items = listOf(MenuItem("Open in New Tab"))
        val close = Menus.show(activity, RectF(20f, 20f, 60f, 60f), items, preview = preview)
        layOut()
        ShadowLooper.idleMainLooper(1, TimeUnit.SECONDS)
        val card = preview.view.parent as View
        assertEquals(1f, card.alpha, 0.01f)
        // Frame by frame.
        ShadowChoreographer.setPaused(true)
        ShadowChoreographer.setFrameDelay(Duration.ofMillis(16))
        close()
        preview.leavesFirst = true
        while (card.alpha > 0f) ShadowLooper.idleMainLooper(16, TimeUnit.MILLISECONDS)
        assertTrue(window.hasOverlays)
        assertTrue("the rest still shows", views(window).filterIsInstance<GlassView>().single().alpha > 0.5f)
    }

    @Test
    fun `a link's page in a card much narrower than the window is left as it is`() {
        val page = View(activity)
        val preview = MenuPreview(page, "Open Link", Size(1000, 800), onClick = {}, onGone = {})
        Menus.show(activity, RectF(20f, 20f, 60f, 60f), listOf(MenuItem("Open in New Tab")), preview = preview)
        layOut()
        assertEquals((page.parent as View).width, page.width)
        assertEquals(1f, page.scaleX, 0f)
        assertFalse("the page in the window will look different", preview.isWhole)
    }

    @Test
    fun `a long heading takes two lines and leaves the actions in sight`() {
        val pane = pane(isDark = false, listOf(MenuItem.heading("example.com/" + "long-path/".repeat(200)), MenuItem("Copy Link")))
        val (heading, action) = views(pane).filterIsInstance<TextView>()
        assertEquals(2, heading.lineCount)
        assertTrue(heading.layout.getEllipsisCount(1) > 0)
        assertEquals(1, action.lineCount)
        assertTrue("${pane.height}", pane.height < 200)
    }

    private fun look(isDark: Boolean) {
        assertEquals(!isDark, activity.isNight)
        val pane = pane(isDark)
        // As when the system switches while the menu is open.
        window.refreshTheme()
        assertEquals(GlassStyle.menu(isDark), pane.style)
        assertEquals(Palette.of(isDark).label, views(pane).filterIsInstance<TextView>().first().currentTextColor)
    }

    private fun pane(isDark: Boolean, items: List<MenuItem> = listOf(MenuItem("Allow"))): GlassView {
        Menus.show(activity, RectF(20f, 20f, 60f, 60f), items, isDark = isDark)
        layOut()
        return views(window).filterIsInstance<GlassView>().single().also { assertTrue(it.width > 0) }
    }

    private fun layOut() {
        window.measure(MeasureSpec.makeMeasureSpec(400, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(600, MeasureSpec.EXACTLY))
        window.layout(0, 0, 400, 600)
    }

    private fun views(view: View): List<View> =
        listOf(view) + if (view is ViewGroup) List(view.childCount) { views(view.getChildAt(it)) }.flatten() else emptyList()
}
