package com.levochkaa.openarc.engine

import org.junit.Assert.assertEquals
import org.junit.Test

class PageStateTest {
    @Test
    fun `the strip under the status bar gives way to the page as it scrolls there`() {
        val page = PageState(themeColor = 1)
        assertEquals(listOf(100, 100, 60, 0, 0), listOf(-20, 0, 40, 100, 900).map { page.statusGap(100, it) })
    }

    @Test
    fun `over a pinned header it stays whole`() {
        assertEquals(100, PageState(topColor = 1).statusGap(100, 900))
    }
}
