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
    fun `the wheel turns by the angle the finger passes`() {
        for (distance in listOf(40f, 100f, 400f)) {
            assertEquals("a quarter circle is a quarter turn", (PI / 2).toFloat(), wheelTurn(distance, 0f, 0f, distance, hub = 5f), 0.001f)
        }
        assertEquals("on past the half turn", 0.2f, wheelTurn(-100f, 10.0335f, -100f, -10.0335f, hub = 5f), 0.001f)
        assertEquals("nothing from the middle outward", 0f, wheelTurn(20f, 0f, 40f, 0f, hub = 5f), 0f)
        assertEquals("nothing at the hub", 0f, wheelTurn(2f, 0f, 0f, 20f, hub = 5f), 0f)
        for (distance in listOf(60f, 200f)) {
            assertEquals("as strong however far", 10f, flingSpeed(distance, 0f, 300f, 480f, hub = 5f, radius = 48f), 0.001f)
        }
    }

    @Test
    fun `a wheel let go moving flies on to an upright turn ahead and at rest rolls to the nearest`() {
        fun turns(degrees: Float, velocity: Float) = wheelLanding(Math.toRadians(degrees.toDouble()).toFloat(), velocity) / (2 * PI).toFloat()
        assertEquals("a strong fling lands turns ahead", 3f, turns(90f, 34f), 0.001f)
        assertEquals(-3f, turns(-90f, -34f), 0.001f)
        assertEquals("moving slowly it still goes on, not back", 1f, turns(64f, 3.7f), 0.001f)
        assertEquals(-1f, turns(-64f, -3.7f), 0.001f)
        assertEquals("moving back it goes back", 0f, turns(64f, -3.7f), 0.001f)
        assertEquals(2f, turns(400f, 3.7f), 0.001f)
        assertEquals(0f, turns(23f, 1f), 0.001f)
        assertEquals(1f, turns(183f, 0f), 0.001f)
    }

    @Test
    fun `the wheel ticks five times a quarter turn`() {
        var now = 0L
        fun WheelTicks.count(degrees: Iterable<Number>, step: Long = 1_000_000_000) = degrees.count {
            now += step
            pass(Math.toRadians(it.toDouble()).toFloat(), now)
        }
        val ticks = WheelTicks()
        assertEquals(5, ticks.count(0..90))
        assertEquals("back over the same quarter", 5, ticks.count(90 downTo 0))
        assertEquals("whole turns keep the count", 40, ticks.count(0..720))
        assertEquals("a jump by whole turns is no turn", 5, ticks.count(0 downTo -90))
        assertEquals("a resting finger does not rattle", 1, WheelTicks().count(listOf(8.5, 10.5, 8.5, 10.5, 8.5)))
        assertTrue("a fast spin does not flood the haptics", WheelTicks().count(0..720, step = 500_000) <= 12)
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
