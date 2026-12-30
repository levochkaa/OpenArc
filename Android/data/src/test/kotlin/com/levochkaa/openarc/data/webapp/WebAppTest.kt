package com.levochkaa.openarc.data.webapp

import android.app.Application
import android.content.Context
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.engine.PageDisplay
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class)
class WebAppTest {
    private val page = "https://example.com/mail/inbox"

    /** What the page script reports for [manifest], as JSON fields. */
    private fun payload(manifest: String?, url: String = page) = JSONObject()
        .put("documentURL", url)
        .put("manifestURL", if (manifest == null) JSONObject.NULL else "https://example.com/mail/app.json")
        .put("manifest", if (manifest == null) JSONObject.NULL else JSONObject(manifest))
        .toString()

    private fun app(manifest: String) = checkNotNull(WebAppOffer.from(payload(manifest), page, "Inbox")).app

    @Test
    fun `a site with a window of its own is an app`() {
        val offer = checkNotNull(
            WebAppOffer.from(
                payload(
                    """{"name":"Example Mail","short_name":"Mail","start_url":"./?source=pwa","display":"standalone",
                    "theme_color":"#F80","background_color":"white","icons":[{"src":"icon.png","sizes":"512x512"}]}""",
                ),
                page, "Inbox",
            ),
        )
        assertEquals("Mail", offer.app.name)
        assertEquals("https://example.com/mail/?source=pwa", offer.app.startUrl)
        assertEquals("https://example.com/mail/", offer.app.scopeUrl)
        assertEquals(PageDisplay.STANDALONE, offer.app.display)
        assertEquals(0xFFFF8800.toInt(), offer.app.themeColor)
        assertEquals(0xFFFFFFFF.toInt(), offer.app.backgroundColor)
        assertEquals("https://example.com/mail/icon.png", offer.iconUrl)
    }

    @Test
    fun `other sites stay in tabs`() {
        assertNull(WebAppOffer.from(null, page, ""))
        assertNull(WebAppOffer.from("not what the script sends", page, ""))
        assertNull(WebAppOffer.from(payload(null), page, ""))
        assertNull(WebAppOffer.from(payload("""{"name":"A"}"""), page, ""))
        assertNull(WebAppOffer.from(payload("""{"name":"A","display":"browser"}"""), page, ""))
        val plain = "http://example.com/"
        assertNull(WebAppOffer.from(payload("""{"display":"standalone"}""", plain), plain, ""))
    }

    @Test
    fun `the display and the name fall back`() {
        assertEquals(PageDisplay.FULLSCREEN, app("""{"display":"fullscreen"}""").display)
        assertEquals(PageDisplay.STANDALONE, app("""{"display":"browser","display_override":["minimal-ui"]}""").display)
        assertEquals("Long Name", app("""{"display":"standalone","name":"Long Name"}""").name)
        assertEquals("Inbox", app("""{"display":"standalone"}""").name)
    }

    @Test
    fun `the same app has the same id from any page`() {
        val manifest = """{"display":"standalone","start_url":"/mail/","id":"/mail"}"""
        val other = "https://example.com/mail/sent"
        assertEquals(app(manifest).id, WebAppOffer.from(payload(manifest, other), other, "")?.app?.id)
        assertNotEquals(app(manifest).id, app("""{"display":"standalone","start_url":"/mail/","id":"/calendar"}""").id)
    }

    @Test
    fun `only the pages under its scope are the app`() {
        val app = app("""{"display":"standalone","start_url":"/mail/","scope":"/mail/"}""")
        assertTrue(app.contains("https://example.com/mail/sent?page=2"))
        assertTrue(app.contains("about:blank"))
        assertFalse(app.contains("https://example.com/mailbox"))
        assertFalse(app.contains("https://example.com/"))
        assertFalse(app.contains("https://example.com.evil.org/mail/"))
        assertFalse(app.contains("http://example.com/mail/"))
        val whole = app("""{"display":"standalone","start_url":"/","scope":"/"}""")
        assertTrue(whole.contains("https://example.com"))
    }

    @Test
    fun `its shortcut keeps all of it`() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val app = app("""{"display":"fullscreen","theme_color":"#102030"}""")
        val intent = app.intent(context)
        assertEquals(app, WebApp.from(intent))
        assertEquals(WebApp.ACTIVITY, intent.component?.className)
        assertNull(WebApp.page(intent))
        val led = app.intent(context, "https://example.com/mail/7")
        assertEquals("https://example.com/mail/7", WebApp.page(led))
        assertEquals("the same task", intent.data, led.data)
        assertNotEquals(intent.data, app.copy(id = "app-0").intent(context).data)
        assertNull(WebApp.from(app.copy(startUrl = "javascript:alert(1)").intent(context)))
        assertNull(WebApp.from(intent.setData(null)))
    }

    @Test
    fun `colors a manifest may have`() {
        assertEquals(0xFF102030.toInt(), WebAppOffer.color(" #102030 "))
        assertEquals(0xFF102030.toInt(), WebAppOffer.color("#102030ff"))
        assertEquals(0xFF112233.toInt(), WebAppOffer.color("#123"))
        assertEquals(0xFFFF0000.toInt(), WebAppOffer.color("Red"))
        for (text in listOf(null, "", "#", "#12", "#10203080", "#zzzzzz", "transparent", "var(--a)")) assertNull(WebAppOffer.color(text))
    }
}
