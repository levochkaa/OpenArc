package com.levochkaa.openarc.browser

import org.junit.Assert.assertEquals
import org.junit.Test

class AppRequestTest {
    @Test
    fun `a shared text gives its address, or itself`() {
        assertEquals("https://example.com/a?b=c", AppRequest.shared("Example page\nhttps://example.com/a?b=c"))
        assertEquals("how tall is a giraffe", AppRequest.shared("how tall is a giraffe"))
        assertEquals(null, AppRequest.shared(null))
    }
}
