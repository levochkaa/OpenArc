package com.levochkaa.openarc.engine.webview

import android.net.Uri
import android.webkit.WebResourceRequest
import android.webkit.WebViewClient
import com.levochkaa.openarc.engine.PageError
import com.levochkaa.openarc.engine.page.OtherApps
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.net.URL

@RunWith(RobolectricTestRunner::class)
class AddressRulesTest {
    @Test
    fun otherAppsGetOnlyTheirAddresses() {
        for (url in listOf("tel:+1", "intent://scan/#Intent;scheme=zxing;end", "market://details?id=a")) assertTrue(url, OtherApps.matches(url))
        for (url in listOf("https://a.com", "HTTP://a.com", "about:blank", "javascript:1", "blob:x", "a.com")) assertFalse(url, OtherApps.matches(url))
    }

    @Test
    fun userAgentsReadAsChrome() {
        val agents = UserAgents(
            "Mozilla/5.0 (Linux; Android 16; Pixel 10 Build/BP1A.250505; wv) AppleWebKit/537.36 (KHTML, like Gecko) " +
                "Version/4.0 Chrome/145.0.7632.218 Mobile Safari/537.36",
        )
        assertEquals(
            "Mozilla/5.0 (Linux; Android 16; Pixel 10) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/145.0.7632.218 Mobile Safari/537.36",
            agents.mobile,
        )
        assertTrue("Chrome/145.0.0.0 Safari" in agents.desktop)
    }

    @Test
    fun anotherSiteLearnsOnlyTheOriginOfAPage() {
        val page = "https://a.com/search?q=car#top"
        assertEquals("https://a.com/search?q=car", referer(page, URL("https://a.com:443/car.png")))
        assertEquals("https://a.com/", referer(page, URL("https://cdn.a.com/car.png")))
        assertEquals("http://a.com:8080/", referer("http://a.com:8080/x", URL("https://b.com/")))
        assertNull(referer(page, URL("http://a.com/car.png")))
        assertNull(referer("about:blank", URL("https://a.com/")))
    }

    @Test
    fun requestKinds() {
        assertEquals(WebViewBlocker.IMAGE, kind("https://a.com/pixel", "image/avif,image/webp"))
        assertEquals(WebViewBlocker.SCRIPT, kind("https://a.com/ads.js?v=1", "*/*"))
        assertEquals(WebViewBlocker.SCRIPT, kind("https://www.googletagmanager.com/gtag/js?id=1", "*/*"))
        assertEquals(WebViewBlocker.FETCH, kind("https://a.com/collect", "*/*"))
        assertEquals(WebViewBlocker.FRAME, kind("https://a.com/frame", "text/html,application/xhtml+xml"))
    }

    @Test
    fun errorKinds() {
        assertEquals(PageError.Kind.OFFLINE, WebPage.errorKind("net::ERR_INTERNET_DISCONNECTED", WebViewClient.ERROR_HOST_LOOKUP))
        assertEquals(PageError.Kind.CONNECTION, WebPage.errorKind("net::ERR_CONNECTION_REFUSED", WebViewClient.ERROR_CONNECT))
        assertEquals(PageError.Kind.OTHER, WebPage.errorKind("net::ERR_UNSAFE_PORT", WebViewClient.ERROR_UNKNOWN))
    }

    private fun kind(url: String, accept: String): Int = WebViewBlocker.requestKind(object : WebResourceRequest {
        override fun getUrl(): Uri = Uri.parse(url)
        override fun isForMainFrame() = false
        override fun isRedirect() = false
        override fun hasGesture() = false
        override fun getMethod() = "GET"
        override fun getRequestHeaders() = mapOf("Accept" to accept)
    }).toInt()
}
