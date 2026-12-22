package com.levochkaa.openarc.data.search

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.data.SearchCandidate
import com.levochkaa.openarc.data.Settings
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.openarc_core.CoreSiteSearch

@RunWith(RobolectricTestRunner::class)
class SearchTest {
    private val settings = Settings(ApplicationProvider.getApplicationContext<Context>())

    @Test
    fun `typed text is an address or a search with the chosen engine`() {
        val resolver = AddressResolver(settings)
        assertEquals("http://one.example", resolver.resolve("one.example")?.url)
        settings.searchEngine.value = "duckDuckGo"
        val search = checkNotNull(resolver.resolve("two words"))
        assertTrue(search.isSearch)
        assertTrue(search.url, search.url.startsWith("https://duckduckgo.com/"))
        assertNull(resolver.resolve("file:///etc/hosts"))
    }

    @Test
    fun `a custom site replaces the built-in one and is kept`() {
        val sites = SiteSearches(settings)
        val builtIn = sites.builtIns().first()
        assertEquals(builtIn, sites.match(builtIn.keyword))
        val own = CoreSiteSearch("3F2504E0-4F89-41D3-9A0C-0305E82C3301", "Mine", builtIn.keyword, "https://mine.example/?q=%s", null)
        sites.save(own)
        assertFalse(builtIn in sites.builtIns())
        assertEquals(own, SiteSearches(settings).match(builtIn.keyword))
        assertEquals("https://mine.example/?q=a+b", sites.url(own, "a b"))
        sites.isDisabled.value = true
        assertNull(sites.match(builtIn.keyword))
    }

    @Test
    fun `open pages are ranked and a removed one stays out`() {
        val pages = listOf(
            SearchCandidate("1", "Fruit", "https://apple.example/", "Tab"),
            SearchCandidate("2", "Other", "https://other.example/", "Tab"),
        )
        val rows = SearchSuggestions.rank("fruit", pages, listOf("fruit salad")).rows
        assertTrue(rows.any { it.kind == SearchSuggestions.Kind.Page("1") })
        assertFalse(rows.any { it.kind == SearchSuggestions.Kind.Page("2") })
        val removed = RemovedSuggestions(settings)
        removed.remove("https://apple.example/")
        assertTrue("https://apple.example/" in RemovedSuggestions(settings))
    }
}
