package com.levochkaa.openarc.ui.shell

import org.junit.Assert.assertEquals
import org.junit.Test

class BarScrollingTest {
    private val scrolling = BarScrolling(returnSlack = 10f)

    @Test
    fun `the bar goes down with the page pixel for pixel`() {
        assertEquals(30f, scrolling.move(30), 0f)
        assertEquals(5f, scrolling.move(35), 0f)
    }

    @Test
    fun `it comes back only after the slack`() {
        scrolling.move(100)
        assertEquals(0f, scrolling.move(94), 0f)
        assertEquals(-6f, scrolling.move(88), 0f)
        assertEquals("a turn starts the slack over", 1f, scrolling.move(89), 0f)
        assertEquals(0f, scrolling.move(84), 0f)
    }

    @Test
    fun `a new page does not move it`() {
        scrolling.move(500)
        scrolling.reset(0)
        assertEquals(0f, scrolling.move(0), 0f)
    }
}
