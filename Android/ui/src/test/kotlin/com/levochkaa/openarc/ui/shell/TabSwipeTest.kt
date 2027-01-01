package com.levochkaa.openarc.ui.shell

import android.content.Context
import android.graphics.Color
import android.os.Looper
import android.view.View
import androidx.test.core.app.ApplicationProvider
import java.time.Duration
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowChoreographer

@RunWith(RobolectricTestRunner::class)
class TabSwipeTest {
    private val context = ApplicationProvider.getApplicationContext<Context>()
    private val stack = StackPose(x = 100f, y = 2300f, width = 90f, height = 120f, angle = 0f, radius = 12f)
    private val geometry = SwipeGeometry(1080f, 2400f, 80f, 2200f, 3f, stack, stack)
    private val cards = CardLayer(context)
    private val flights = CardLayer(context)
    private val page = PageCard(null, Color.BLUE, 1080f)
    private val second = PageCard(null, Color.BLUE, 1080f)
    private val third = PageCard(null, Color.BLUE, 1080f)

    @Before
    fun setUp() {
        ShadowChoreographer.setPaused(true)
        ShadowChoreographer.setFrameDelay(Duration.ofMillis(8))
    }

    private fun idle(milliseconds: Long) = shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(milliseconds))

    private fun swipe(outgoing: PageCard, incoming: PageCard, from: CardPose? = null) = TabSwipe(
        geometry, TabSwipe.Kind.SIDEWAYS, direction = 1, outgoing, incoming, dp = 3f, cards, flights, View(context), from = from,
    ) {}

    @Test
    fun `the next swipe takes the page's card where the last one has it`() {
        var ended = 0
        val first = swipe(page, second)
        first.move(x = 800f, y = 2300f, dx = 450f, dy = 0f)
        idle(200)
        first.land(isBackCard = false, staysHidden = false) { ended++ }
        idle(60)
        assertSame(second, first.handOver(keepsIncoming = true))
        val reached = CardPose().also { it.set(second.pose) }
        assertTrue("On its way: ${reached.scale}", reached.scale < 0.99f)

        val next = swipe(second, third, from = reached)
        assertEquals("No jump", reached.x, second.pose.x, 0f)
        assertEquals("No jump", reached.scale, second.pose.scale, 0f)
        idle(16)
        assertTrue("A frame later ${second.pose.scale}", second.pose.scale - reached.scale in 0f..0.08f)
        next.move(x = 800f, y = 2300f, dx = 450f, dy = 0f)
        idle(600)
        assertEquals("The first one still comes to its end", 1, ended)
        assertTrue("The card is under the second finger", second.pose.scale < 0.99f)
        assertEquals("Beside the third tab's", second.pose.y, third.pose.y, 0.5f)
    }
}
