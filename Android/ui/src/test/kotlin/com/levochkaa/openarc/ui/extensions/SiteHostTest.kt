package com.levochkaa.openarc.ui.extensions

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SiteHostTest {
    @Test
    fun anAddressGivesItsHost() {
        assertEquals("example.com", siteHost(" https://www.Example.com:8080/a?b#c "))
        assertEquals("news.example.com", siteHost("news.example.com/today"))
        assertEquals("example.com", siteHost("person@example.com."))
    }

    @Test
    fun aNameInAnotherScriptIsSentAsTheWireHasIt() = assertEquals("xn--e1afmkfd.xn--p1ai", siteHost("пример.рф"))

    @Test
    fun whatIsNoSiteIsRefused() {
        for (text in listOf("", "  ", "localhost", "two words.com", "https://", "...")) assertNull(text, siteHost(text))
    }
}
