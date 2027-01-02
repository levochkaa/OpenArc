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
    fun `a finger and its fling carry the bar, a script does not`() {
        scrolling.carry(isTouching = false, now = 0)
        assertEquals(false, scrolling.isCarried)
        scrolling.carry(isTouching = true, now = 1000)
        scrolling.carry(isTouching = false, now = 1016)
        assertEquals(true, scrolling.isCarried)
        scrolling.carry(isTouching = false, now = 1300)
        assertEquals("the fling ended before", false, scrolling.isCarried)
    }

    @Test
    fun `a tap that brings the bar back wins over the fling under it`() {
        scrolling.carry(isTouching = true, now = 1000)
        scrolling.letGo()
        scrolling.carry(isTouching = false, now = 1016)
        assertEquals(false, scrolling.isCarried)
        scrolling.carry(isTouching = true, now = 1032)
        assertEquals(true, scrolling.isCarried)
    }

    @Test
    fun `let go past the middle it goes down, short of it it comes back, whichever way it went`() {
        for (offset in listOf(100, 50)) {
            scrolling.move(offset)
            assertEquals(0f, scrolling.rest(0.49f), 0f)
            assertEquals(1f, scrolling.rest(0.5f), 0f)
            assertEquals(1f, scrolling.rest(0.95f), 0f)
        }
    }

    @Test
    fun `a new page does not move it`() {
        scrolling.move(500)
        scrolling.reset(0)
        assertEquals(0f, scrolling.move(0), 0f)
    }
}
