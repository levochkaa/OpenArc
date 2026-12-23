package com.levochkaa.openarc.ui.shell

import org.junit.Assert.assertEquals
import org.junit.Test

class PageMenusTest {
    @Test
    fun aLinksTitleDropsTheUsualStart() {
        assertEquals("example.com/a?b=http://c", PageMenus.menuTitle("https://www.example.com/a?b=http://c"))
        assertEquals("www2.example.com", PageMenus.menuTitle("HTTP://www2.example.com"))
        assertEquals("mailto:a@example.com", PageMenus.menuTitle("mailto:a@example.com"))
    }
}
