package com.levochkaa.openarc.ui.spaces

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class StripPlacesTest {
    @Test
    fun `a rail stands on its end and widens under a held finger`() {
        val rail = StripPlaces(4, 560f, isRail = true, density = 1f)
        assertFalse(rail.overflows)
        val rest = rail.shape(lift = 0f, spread = 0f)
        assertEquals(560f, rest.start + rest.length, 0.01f)
        assertEquals(212f, rest.length, 0.01f)
        assertEquals(48f, rest.across, 0.01f)
        assertEquals(50f, rest.step, 0.01f)

        val held = rail.shape(lift = 1f, spread = 1f)
        assertEquals(76f, held.across, 0.01f)
        assertEquals(257f, held.length, 0.01f)
        assertEquals(570.5f, held.start + held.length, 0.01f)
        assertTrue(held.lensAcross <= SpaceStrip.RAIL_WIDTH)
    }

    @Test
    fun `Spaces past the end go under More`() {
        val rail = StripPlaces(12, 400f, isRail = true, density = 1f)
        assertTrue(rail.overflows)
        assertEquals(6, rail.count)
        // The gap and More are after the pane.
        assertEquals(340f, rail.shape(0f, 0f).run { start + length }, 0.01f)

        val row = StripPlaces(12, 379f, isRail = false, density = 1f)
        assertEquals(5, row.count)
        assertTrue(row.start >= 0 && row.start + row.length + 60 <= 379.01f)
        assertEquals(0, StripPlaces(3, 20f, isRail = true, density = 1f).count)
    }
}
