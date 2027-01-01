package com.levochkaa.openarc.engine.page

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LinkChainTest {
    private var now = 1_000L
    private val chain = LinkChain { now }

    private fun tap() = chain.onNavigation(isByPage = true, isUserAction = true, isRedirect = false)
    private fun byItself() = chain.onNavigation(isByPage = true, isUserAction = false, isRedirect = false)
    private fun redirect() = chain.onNavigation(isByPage = true, isUserAction = false, isRedirect = true)
    private fun browser(isRedirect: Boolean = false) = chain.onNavigation(isByPage = false, isUserAction = false, isRedirect)

    @Test
    fun `a tap covers the redirects after it, the server's and a page's own`() {
        assertFalse(chain.isByPerson)
        tap()
        assertTrue(chain.isByPerson)
        redirect()
        byItself()
        assertTrue(chain.isByPerson)
        now += 15_000
        assertTrue(chain.isByPerson)
        now += 1
        assertFalse("nobody waits that long", chain.isByPerson)
        byItself()
        assertFalse(chain.isByPerson)
    }

    @Test
    fun `once an app has opened, only another tap opens one`() {
        tap()
        chain.onLeft()
        byItself()
        assertTrue(chain.hasJustLeft)
        assertFalse(chain.isByPerson)
        now += 2_000
        tap()
        assertTrue("the page's script still counts as the person", chain.hasJustLeft)
        now += 13_001
        assertFalse("the person may be back long since", chain.hasJustLeft)
        tap()
        assertFalse(chain.hasJustLeft)
        assertTrue(chain.isByPerson)
    }

    @Test
    fun `a page left alone, a typed address and the way back are no links`() {
        byItself()
        assertFalse(chain.isByPerson)
        tap()
        chain.onLoad()
        browser()
        browser(isRedirect = true)
        byItself()
        assertFalse(chain.isByPerson)
        tap()
        chain.onNavigation(isByPage = true, isUserAction = true, isRedirect = false, isHistory = true)
        byItself()
        assertFalse(chain.isByPerson)
    }

    @Test
    fun `a link from another app counts as a tap until something else loads`() {
        val url = "https://short.com/1"
        // The engine may begin the load before it hears of the app, or after.
        for (begins in listOf(true, false)) {
            chain.onLoad()
            if (begins) browser()
            chain.onSent(url)
            now += 60_000
            if (!begins) browser()
            assertEquals(!begins, chain.isByPerson)
            assertEquals(url, chain.sent)
            now -= 60_000
        }
        now += 60_000
        browser(isRedirect = true)
        byItself()
        assertTrue(chain.isByPerson)
        tap()
        assertNull("the person went on from there", chain.sent)
        chain.onSent(url)
        chain.onLoad()
        browser()
        assertFalse(chain.isByPerson)
        assertNull(chain.sent)
    }
}
