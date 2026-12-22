package com.levochkaa.openarc.ui.shell

import kotlin.math.PI
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SwipesTest {
    @Test
    fun `a sideways swipe lands past a third of the way or on a flick, never backwards`() {
        assertTrue(SwipeRules.landsSideways(130f, 0f, 400f))
        assertTrue(SwipeRules.landsSideways(20f, 500f, 400f))
        assertFalse(SwipeRules.landsSideways(100f, 100f, 400f))
        assertFalse(SwipeRules.landsSideways(-5f, 900f, 400f))
    }

    @Test
    fun `a lifted tab lands unless the finger heads back down`() {
        assertTrue(SwipeRules.landsUp(60f, 0f))
        assertFalse(SwipeRules.landsUp(60f, 400f))
        assertFalse(SwipeRules.landsUp(20f, -900f))
    }

    @Test
    fun `search closes on any move down, the page menu on a long one`() {
        assertTrue(PanelRules.closes(isSearch = true, dy = 3f, velocity = 0f, goesUp = false))
        assertFalse(PanelRules.closes(isSearch = true, dy = 200f, velocity = 0f, goesUp = true))
        assertFalse(PanelRules.closes(isSearch = false, dy = 40f, velocity = 0f, goesUp = false))
        assertTrue(PanelRules.closes(isSearch = false, dy = 90f, velocity = 0f, goesUp = false))
        assertTrue(PanelRules.closes(isSearch = false, dy = 5f, velocity = 700f, goesUp = false))
    }

    @Test
    fun `a flicked panel closes quicker than a released one`() {
        assertEquals(0.24f, PanelRules.closingTime(600f, 3000f), 0.001f)
        assertEquals(0.6f, PanelRules.closingTime(900f, 0f), 0.001f)
    }

    @Test
    fun `the wheel turns with the rim and settles upright`() {
        assertEquals(1f, wheelTurn(10f, 0f, 0f, 20f, rim = 20f, deadZone = 5f), 0.001f)
        assertEquals("nothing at the hub", 0f, wheelTurn(2f, 0f, 0f, 20f, rim = 20f, deadZone = 5f), 0f)
        assertEquals(0f, WheelLanding.of(0.4f, 0f).turn, 0f)
        val flung = WheelLanding.of(0.4f, 14f)
        assertTrue(flung.coasts)
        assertEquals((2 * PI).toFloat(), flung.turn, 0.001f)
    }

    @Test
    fun `the page starts whole and ends as a card with the status strip cut off`() {
        val whole = CardShape.of(1080f, 2400f, 100f, 3f, share = 0f, lift = 0f)
        assertEquals(1f, whole.scale, 0f)
        assertEquals(1200f, whole.y, 0f)
        assertEquals(0f, whole.cut, 0f)
        val card = CardShape.of(1080f, 2400f, 100f, 3f, share = 1f, lift = 0f)
        assertEquals((1080 - 63) / 1080f, card.scale, 0.0001f)
        assertEquals(100f, card.cut, 0f)
        assertEquals("its cut top edge stays at the status bar", 100f, card.y - 1200 * card.scale + 100 * card.scale, 0.01f)
    }
}
