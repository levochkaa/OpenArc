package com.levochkaa.openarc.data.webapp

import android.app.Application
import com.levochkaa.openarc.data.workspace.FakePageEngine
import com.levochkaa.openarc.engine.PageHit
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class)
class LinkPagesTest {
    private val engine = FakePageEngine()
    private val inBrowser = mutableListOf<String>()
    private val bars = mutableListOf<Int>()
    private var isClosed = false
    private val pages = LinkPages(engine).apply {
        listener = object : SitePages.Listener {
            override fun onOpenInBrowser(url: String) {
                inBrowser += url
            }

            override fun onWindowClosed() {
                isClosed = true
            }

            override fun onLongPress(hit: PageHit) = Unit

            override fun onFullscreen(isFullscreen: Boolean) = Unit

            override fun onPull(distance: Float, released: Boolean) = Unit

            override fun onBar(down: Int) {
                bars += down
            }
        }
    }

    @Test
    fun `back goes through the page's history and then has nowhere to go`() {
        assertFalse(pages.goBack())
        pages.open("https://example.com/")
        assertFalse("the first page leads back to the app", pages.canGoBack)
        engine.finish("https://example.com/next", "Next")
        assertTrue(pages.canGoBack && pages.goBack())
        assertEquals(listOf("https://example.com/next"), engine.backs)
    }

    @Test
    fun `a sign-in the page opens lies over it and only the page in sight moves the bar`() {
        pages.open("https://example.com/")
        val first = engine.pages.keys.first()
        engine.openPopup("sign-in", "https://accounts.example.org/", first)
        engine.listener?.onBar(first, 10)
        engine.listener?.onBar("sign-in", 20)
        assertEquals(listOf(20), bars)
        engine.pages.remove("sign-in")
        engine.listener?.onClosed("sign-in")
        assertFalse(isClosed)
        assertEquals(first, engine.selectedId)
        engine.listener?.onClosed(first)
        assertTrue("a page that closes itself closes the window", isClosed)
    }

    @Test
    fun `a page for a tab opens in the browser`() {
        pages.open("https://example.com/")
        engine.openPopup("behind", "https://example.org/a", engine.pages.keys.first(), inBackground = true)
        assertEquals(listOf("https://example.org/a"), inBrowser)
        assertEquals(1, pages.pages.value.size)
    }
}
