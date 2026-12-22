package com.levochkaa.openarc.data.search

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import com.levochkaa.openarc.data.SearchCandidate
import com.levochkaa.openarc.data.Settings
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class SearchListTest {
    private val settings = Settings(ApplicationProvider.getApplicationContext<Context>())

    @Test
    fun `an assistant stands beside a web search and not beside an address`() {
        val search = SearchList.of("two words", emptyList(), ai = AiSearch.CLAUDE)
        assertEquals(AiSearch.CLAUDE, search.assistant)
        assertEquals(0, search.searchIndex)
        assertNull(SearchList.of("one.example", emptyList(), ai = AiSearch.CLAUDE).assistant)
        assertNull(SearchList.of("two words", emptyList()).assistant)
    }

    @Test
    fun `the offered site comes first and a chosen one has its search alone`() {
        val site = SiteSearches(settings).builtIns().first()
        val pages = listOf(SearchCandidate("1", site.keyword, "https://one.example/", "Tab"))
        val list = SearchList.of(site.keyword, pages, offer = site)
        assertEquals(SearchSuggestions.Kind.Offer(site), list.rows.first().kind)
        assertEquals(1, list.searchIndex)
        assertEquals(1, SearchList.of("cats", pages, listOf("cats and dogs"), scope = site).rows.size)
    }

    @Test
    fun `the assistant is Google's until another is chosen`() {
        assertEquals(AiSearch.GOOGLE_AI, AiSearch.current(settings))
        settings.aiSearch.value = "off"
        assertEquals(AiSearch.OFF, AiSearch.current(settings))
        assertNull(AiSearch.OPENARC_CHAT.url("cats"))
        assertTrue(AiSearch.PERPLEXITY.url("two cats").orEmpty().contains("cats"))
    }

    @Test
    fun `only the last of quick queries is asked`() = runBlocking {
        MockWebServer().use { server ->
            server.start()
            server.enqueue(MockResponse(body = """["cats",["cats","cats and dogs"]]"""))
            val changed = CompletableDeferred<Unit>()
            val web = WebSuggestions(this, address = { server.url("/$it").toString() }) { changed.complete(Unit) }
            web.request("ca")
            web.request("cats")
            withTimeout(5000) { changed.await() }
            assertEquals(1, server.requestCount)
            assertEquals("/cats", server.takeRequest().url.encodedPath)
            assertEquals(listOf("cats", "cats and dogs"), web.of("Cats"))
            assertTrue(web.of("cat").isEmpty())
            web.request(null)
            assertTrue(web.of("cats").isEmpty())
        }
    }
}
