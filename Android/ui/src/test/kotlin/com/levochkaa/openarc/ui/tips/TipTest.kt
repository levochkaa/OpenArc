package com.levochkaa.openarc.ui.tips

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class TipTest {
    @Test
    fun eachTipComesOnceInOrder() {
        val shown = generateSequence(0) { it + 1 }.map { Tip.next(it, Tip.PAGES_BETWEEN) }.takeWhile { it != null }.toList()
        assertEquals(Tip.entries, shown)
        assertNull(Tip.next(99, 10))
    }

    @Test
    fun twoPagesPassBetweenTips() {
        assertNull(Tip.next(1, 0))
        assertNull(Tip.next(1, 1))
        assertEquals(Tip.SEARCH, Tip.next(1, 2))
    }
}
