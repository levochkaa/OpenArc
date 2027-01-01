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

    @Test
    fun aLongLinksTitleIsShortAndKeepsTheSite() {
        val path = "a".repeat(2000)
        assertEquals("example.com/" + path.take(43) + "…", PageMenus.menuTitle("https://www.example.com/$path"))
        assertEquals("evil.example/a", PageMenus.menuTitle("https://bank.example@evil.example/a"))
        val site = "bank.example." + "a".repeat(50) + ".evil.example"
        assertEquals("…" + site.takeLast(55), PageMenus.menuTitle("https://$site/a"))
    }
}
