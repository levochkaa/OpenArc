package com.levochkaa.openarc.engine.chromium

import org.junit.Assert.assertEquals
import org.junit.Test

class SleepingPagesTest {
    @Test
    fun `the device's memory sets how many pages stay awake`() {
        val limits = listOf(1.8, 3.7, 5.4, 7.4, 11.2, 23.0).map { SleepingPages.limit((it * (1L shl 30)).toLong()) }
        assertEquals(listOf(3, 4, 6, 8, 12, 16), limits)
    }

    @Test
    fun `the pages shown longest ago go to sleep`() {
        val shown = mapOf("a" to 5L, "b" to 9L, "c" to 1L, "d" to 7L)
        assertEquals(listOf("a", "c"), SleepingPages.surplus(shown.keys.toList(), 2, shown::getValue))
        assertEquals(emptyList<String>(), SleepingPages.surplus(shown.keys.toList(), 4, shown::getValue))
    }
}
