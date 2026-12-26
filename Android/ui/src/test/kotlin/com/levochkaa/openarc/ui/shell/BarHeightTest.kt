package com.levochkaa.openarc.ui.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class BarHeightTest {
    @Test
    fun `the controls stand above the gesture way home, however much of it a maker reports`() {
        assertEquals(76f, BarView.height(bottom = 24f, gestures = 32f, isCollapsed = false))
        assertEquals(76f, BarView.height(bottom = 0f, gestures = 48f, isCollapsed = false))
        assertEquals(64f, BarView.height(bottom = 0f, gestures = 0f, isCollapsed = false))
    }

    @Test
    fun `the controls stand above the system's buttons`() {
        assertEquals(112f, BarView.height(bottom = 48f, gestures = 48f, isCollapsed = false))
    }

    @Test
    fun `a phone on its side gets a lower bar`() {
        assertEquals(60f, BarView.height(bottom = 24f, gestures = 32f, isCollapsed = false, isLow = true))
        assertEquals(100f, BarView.height(bottom = 48f, gestures = 48f, isCollapsed = false, isLow = true))
    }

    @Test
    fun `scrolled down, only the system's strip is left`() {
        assertEquals(24f, BarView.height(bottom = 24f, gestures = 32f, isCollapsed = true))
        assertEquals(12f, BarView.height(bottom = 0f, gestures = 32f, isCollapsed = true))
    }

    @Test
    fun `a bar that hides leaves nothing but the strip under the system's buttons`() {
        assertEquals(0f, BarView.height(bottom = 24f, gestures = 32f, isCollapsed = true, hides = true))
        assertEquals(0f, BarView.height(bottom = 0f, gestures = 0f, isCollapsed = true, hides = true))
        assertEquals(48f, BarView.height(bottom = 48f, gestures = 48f, isCollapsed = true, hides = true))
        assertEquals(76f, BarView.height(bottom = 24f, gestures = 32f, isCollapsed = false, hides = true))
    }

    @Test
    fun `a swipe along the bar may rise or fall`() {
        assertTrue(BarView.isSideways(dx = -30f, dy = -34f))
        assertTrue(BarView.isSideways(dx = 30f, dy = 20f))
        assertFalse(BarView.isSideways(dx = 20f, dy = -40f))
    }
}
