package com.levochkaa.openarc.ui.spaces

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class TitleHandoverTest {
    @Test
    fun `a jump over several Spaces shows only the name left and the name chosen`() {
        val jump = TitleHandover("one", "four", lead = 0f, start = 0f, target = 3)
        assertEquals(0f, jump.distance("one", 0f)!!, 0.001f)
        assertEquals(1f, jump.distance("four", 0f)!!, 0.001f)
        // Half way one name is gone and the other has not begun to show.
        assertEquals(-0.5f, jump.distance("one", 1.5f)!!, 0.001f)
        assertEquals(0.5f, jump.distance("four", 1.5f)!!, 0.001f)
        assertEquals(0f, jump.distance("four", 3f)!!, 0.001f)
        assertNull(jump.distance("two", 1f))
        assertNull(jump.distance("three", 2f))
    }

    @Test
    fun `names go the other way back, and go on from where a finger let go`() {
        val back = TitleHandover("three", "one", lead = 0f, start = 2f, target = 0)
        assertEquals(0.5f, back.distance("three", 1f)!!, 0.001f)
        assertEquals(-0.5f, back.distance("one", 1f)!!, 0.001f)

        val released = TitleHandover("one", "two", lead = -0.3f, start = 0.3f, target = 1)
        assertEquals(-0.3f, released.distance("one", 0.3f)!!, 0.001f)
        assertEquals(-1f, released.distance("one", 1f)!!, 0.001f)
        val returned = TitleHandover("one", "one", lead = -0.3f, start = 0.3f, target = 0)
        assertEquals(-0.3f, returned.distance("one", 0.3f)!!, 0.001f)
        assertEquals(0f, returned.distance("one", 0f)!!, 0.001f)
    }
}
