package com.levochkaa.openarc.data.webapp

import android.app.Application
import com.levochkaa.openarc.data.workspace.FakePageEngine
import com.levochkaa.openarc.engine.PageDialog
import com.levochkaa.openarc.engine.PageDialogResponse
import com.levochkaa.openarc.engine.PageDisplay
import com.levochkaa.openarc.engine.PageHit
import com.levochkaa.openarc.engine.PagePermission
import com.levochkaa.openarc.engine.PagePermissionRequest
import com.levochkaa.openarc.engine.PageState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class)
class WebAppPagesTest {
    private val app = WebApp("app-1", "Mail", "https://example.com/mail/", "https://example.com/mail/", PageDisplay.STANDALONE)
    private val engine = FakePageEngine()
    private val inBrowser = mutableListOf<String>()
    private var isAppClosed = false
    private val pages = WebAppPages(engine, app).apply {
        listener = object : SitePages.Listener {
            override fun onOpenInBrowser(url: String) {
                inBrowser += url
            }

            override fun onWindowClosed() {
                isAppClosed = true
            }

            override fun onLongPress(hit: PageHit) = Unit

            override fun onFullscreen(isFullscreen: Boolean) = Unit

            override fun onPull(distance: Float, released: Boolean) = Unit
        }
    }
    private val first get() = engine.pages.keys.first()

    @Test
    fun `it comes back where it was, but not at another site`() {
        pages.open("https://example.com/mail/sent")
        assertEquals("https://example.com/mail/sent", engine.selected?.url)
        val other = FakePageEngine()
        WebAppPages(other, app).open("https://example.org/")
        assertEquals(listOf(app.startUrl), other.loads)
    }

    @Test
    fun `a notification's page shows in the app's own window`() {
        pages.open()
        val own = first
        engine.openPopup("over", "https://example.org/", own)
        pages.open("https://example.com/mail/7")
        assertEquals(setOf(own), engine.pages.keys)
        assertEquals("https://example.com/mail/7", engine.selected?.url)
        pages.open("https://example.org/")
        pages.open()
        assertEquals("another site's address and the shortcut change nothing", 2, engine.loads.size)
    }

    @Test
    fun `leaving another site leads to the last page of the app`() {
        pages.open()
        engine.finish("https://example.com/mail/sent", "Sent")
        engine.finish("https://example.org/", "Elsewhere")
        engine.finish("https://example.org/deeper", "Elsewhere")
        assertEquals("https://example.com/mail/sent", pages.appUrl)
        pages.leaveSite()
        engine.finish("https://example.org/", "Elsewhere")
        assertEquals(listOf("https://example.org/deeper", "https://example.org/"), engine.backs)
        engine.finish("https://example.com/mail/sent", "Sent")
        engine.finish("https://example.org/again", "Elsewhere")
        assertEquals("the person goes on by themselves", 2, engine.backs.size)
        assertEquals("nothing loads again", listOf(app.startUrl), engine.loads)
    }

    @Test
    fun `a site without a way back is left all the same`() {
        pages.open()
        engine.listener?.onState(first, PageState(url = "https://example.org/", canGoBack = false))
        pages.leaveSite()
        assertEquals(app.startUrl, engine.loads.last())
        engine.finish("https://example.org/0", "Elsewhere")
        pages.leaveSite()
        repeat(30) { engine.finish("https://example.org/${it + 1}", "It sends the person on") }
        assertEquals(19, engine.backs.size)
        assertEquals(app.startUrl, engine.loads.last())
    }

    @Test
    fun `a window the app opens lies over it until it closes`() {
        pages.open()
        val opener = first
        engine.openPopup("sign-in", "https://accounts.example.org/", opener)
        assertTrue(pages.hasPopup)
        assertEquals("sign-in", engine.selectedId)
        assertEquals("the app's own page is behind", app.startUrl, pages.appUrl)
        engine.pages.remove("sign-in")
        engine.listener?.onClosed("sign-in")
        assertEquals(opener, engine.selectedId)
        assertFalse(isAppClosed)

        engine.openPopup("other", "https://example.org/", opener)
        assertTrue("back closes it", pages.goBack())
        assertEquals(setOf(opener), engine.pages.keys)
        assertFalse("the app itself stays", pages.goBack())
        engine.listener?.onClosed(opener)
        assertTrue(isAppClosed)
    }

    @Test
    fun `tabs belong to the browser`() {
        pages.open()
        engine.openPopup("behind", "https://example.org/a", first, inBackground = true)
        engine.listener?.onOpenInNewTab("https://example.org/b", inBackground = false, isPrivate = true)
        assertEquals(listOf("https://example.org/a", "https://example.org/b"), inBrowser)
        assertEquals(1, pages.pages.value.size)
        engine.openPopup("file", "file:///etc/hosts", first)
        assertEquals(setOf(first), engine.pages.keys)
        assertEquals(2, inBrowser.size)
    }

    @Test
    fun `only the page in sight asks`() {
        pages.open()
        val opener = first
        val question = PageDialog("1", opener, "example.com", "Hello", PageDialog.Kind.Alert)
        engine.listener?.onDialog(question)
        assertEquals(question, pages.dialog.value)
        val request = PagePermissionRequest("2", opener, "https://example.com", setOf(PagePermission.CAMERA))
        engine.listener?.onPermissionRequest(request)
        engine.openPopup("over", "https://example.org/", opener)
        assertNull(pages.dialog.value)
        assertEquals(PageDialogResponse.Cancel, engine.answers["1"])
        assertNull(pages.permission.value)
        engine.listener?.onDialog(question.copy(id = "3"))
        assertEquals(PageDialogResponse.Cancel, engine.answers["3"])
        pages.goBack()
        assertEquals(request, pages.permission.value)
        pages.answerPermission("2", setOf(PagePermission.CAMERA), remember = true)
        assertEquals(setOf(PagePermission.CAMERA), engine.answers["2"])
        assertNull(pages.permission.value)
    }

    @Test
    fun `a page without an address yet keeps the one it was given`() {
        pages.open()
        engine.listener?.onState(first, PageState(isLoading = true))
        assertEquals(app.startUrl, pages.top?.url)
    }
}
