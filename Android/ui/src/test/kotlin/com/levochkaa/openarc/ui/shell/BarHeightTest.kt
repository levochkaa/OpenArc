package com.levochkaa.openarc.ui.shell

import org.junit.Assert.assertEquals
import org.junit.Test

class BarHeightTest {
    @Test
    fun `the controls stand above the gesture way home`() {
        assertEquals(84f, BarView.height(bottom = 24f, gestures = 32f, isCollapsed = false))
        assertEquals(84f, BarView.height(bottom = 0f, gestures = 32f, isCollapsed = false))
    }

    @Test
    fun `the controls stand above the system's buttons`() {
        assertEquals(100f, BarView.height(bottom = 48f, gestures = 48f, isCollapsed = false))
    }

    @Test
    fun `scrolled down, only the system's strip is left`() {
        assertEquals(24f, BarView.height(bottom = 24f, gestures = 32f, isCollapsed = true))
        assertEquals(12f, BarView.height(bottom = 0f, gestures = 32f, isCollapsed = true))
    }
}
