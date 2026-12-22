package com.levochkaa.openarc.ui.switcher

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class FaviconsTest {
    @Test
    fun `only a web page has a site to take an icon from`() {
        assertEquals("example.com", Favicons.host("https://example.com/a?b=c"))
        for (url in listOf("about:blank", "openarc://chat/1", "")) assertNull(url, Favicons.host(url))
    }
}
