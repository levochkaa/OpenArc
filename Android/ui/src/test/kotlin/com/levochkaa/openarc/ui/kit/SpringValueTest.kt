package com.levochkaa.openarc.ui.kit

import android.os.Looper
import java.time.Duration
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowChoreographer

@RunWith(RobolectricTestRunner::class)
class SpringValueTest {
    private val seen = mutableListOf<Float>()
    private val value = SpringValue { seen += it }

    @Before
    fun setUp() {
        ShadowChoreographer.setPaused(true)
        ShadowChoreographer.setFrameDelay(Duration.ofMillis(16))
    }

    @After
    fun tearDown() {
        Motion.isReduced = false
    }

    @Test
    fun motionTurnedOffMidwayEndsAtTheTarget() {
        var hasEnded = false
        value.animateTo(1f, Spring(0.28f), threshold = 0.002f) { hasEnded = true }
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(50))
        assertTrue(value.isRunning)
        Motion.isReduced = true
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(50))
        assertFalse(value.isRunning)
        assertTrue(hasEnded)
        assertEquals(1f, value.value, 0f)
        assertTrue(seen.none(Float::isNaN))
    }
}
