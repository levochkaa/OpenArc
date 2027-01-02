package com.levochkaa.openarc.ui.switcher

import android.graphics.Rect
import androidx.core.graphics.Insets
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class TabPlacesTest {
    private val pose = Pose()

    private fun grid(width: Int, height: Int, count: Int, isFoldable: Boolean = false, hinge: Rect? = null) =
        TabGrid(width.toFloat(), height.toFloat(), Insets.of(0, 24, 0, 24), count, 1f, isFoldable, hinge = hinge)

    @Test
    fun `the row keeps its ends in the middle and its order from left to right`() {
        for (count in listOf(1, 2, 3, 40)) {
            val row = TabRow(360f, 800f, 24f, count, 1f)
            for (end in setOf(0, count - 1)) {
                row.place(end, end.toFloat(), pose)
                assertEquals("card $end of $count", 180f, pose.x, 0.5f)
            }
            var position = 0f
            while (position <= count - 1) {
                var last = Float.NEGATIVE_INFINITY
                for (index in 0 until count) {
                    row.place(index, position, pose)
                    assertTrue("card $index of $count at $position", pose.left >= last)
                    last = pose.left
                }
                position += 0.25f
            }
        }
    }

    @Test
    fun `older cards come forward behind one on its way up`() {
        val row = TabRow(402f, 874f, 62f, 4, 1f)
        val rest = Pose().also { row.place(1, 2f, it) }
        row.place(1, 2f, pose, row.recession(-120f))
        assertEquals(8f, pose.left - rest.left, 4f)
        assertTrue(pose.height > rest.height && pose.dim < rest.dim && pose.caption > rest.caption)
        // Off the top, the card leaves its place to the next one, and that goes no further.
        for (index in 0..1) {
            val next = Pose().also { row.place(index + 1, 2f, it) }
            row.place(index, 2f, pose, row.recession(-2000f))
            assertEquals(next.left, pose.left, 0.01f)
            assertEquals(next.height, pose.height, 0.01f)
            assertEquals(next.dim, pose.dim, 0.001f)
        }
    }

    @Test
    fun `the card in the middle follows the newer one`() {
        val row = TabRow(402f, 874f, 62f, 4, 1f)
        val rest = Pose().also { row.place(2, 2f, it) }
        row.place(2, 2f, pose, row.recession(136f))
        assertEquals(18f, rest.left - pose.left, 4f)
        row.place(2, 2f, pose, row.recession(-115f))
        assertEquals(21.5f, pose.left - rest.left, 4.5f)
        assertEquals(rest.height, pose.height, 0f)
    }

    @Test
    fun `older cards recede behind one pulled down`() {
        val row = TabRow(402f, 874f, 62f, 4, 1f)
        for (index in 0..1) {
            val rest = Pose().also { row.place(index, 2f, it) }
            row.place(index, 2f, pose, row.recession(175f))
            assertTrue(pose.left < rest.left && pose.height < rest.height)
            assertTrue(pose.dim > rest.dim && pose.caption < rest.caption)
            assertEquals(rest.y, pose.y, 0f)
            if (index == 1) {
                assertEquals(8f, rest.left - pose.left, 2f)
                assertEquals(0.99f, pose.height / rest.height, 0.005f)
            }
        }
    }

    @Test
    fun `a flick moves the row one card at least and a slow drag settles on the nearest`() {
        assertEquals(6, TabRow.landing(5.1f, 0.5f, isFlick = true))
        assertEquals(5, TabRow.landing(5.9f, -0.5f, isFlick = true))
        assertEquals(5, TabRow.landing(5.4f, 0f, isFlick = false))
        assertEquals(8, TabRow.landing(5.1f, 20f, isFlick = true))
    }

    @Test
    fun `tiles stay inside every window and apart from each other`() {
        for ((width, height) in listOf(320 to 480, 360 to 800, 800 to 360, 600 to 960, 1280 to 800, 1920 to 1200)) {
            for (count in listOf(1, 2, 3, 40)) {
                val grid = grid(width, height, count)
                val frames = (0 until count).map { index ->
                    grid.place(index, 0f, pose)
                    listOf(pose.left, pose.top, pose.right, pose.bottom)
                }
                assertTrue(frames.all { (left, _, right, _) -> left >= 0 && right <= width })
                assertTrue(frames.last()[3] <= grid.contentHeight)
                for ((a, b) in frames.zipWithNext()) assertTrue("$width×$height, $count", b[0] >= a[2] || b[1] >= a[3])
            }
        }
    }

    @Test
    fun `a camera at the side narrows only a window that is not large both ways`() {
        val camera = Insets.of(48, 24, 0, 24)
        assertEquals(camera, switcherInsets(camera, 915, 412, 1f))
        assertEquals(Insets.of(0, 24, 0, 24), switcherInsets(camera, 823, 707, 1f))
    }

    @Test
    fun `no tile crosses a half folded hinge`() {
        val hinge = Rect(400, 0, 440, 700)
        val grid = grid(840, 700, 9, isFoldable = true, hinge = hinge)
        for (index in 0 until 9) {
            grid.place(index, 0f, pose)
            assertTrue(pose.right <= hinge.left || pose.left >= hinge.right)
        }
    }

    @Test
    fun `a pinch goes to the switcher, a neighbor or back`() {
        fun lift(scale: Float, x: Float, index: Int = 1, direction: Int = 1) = PagePinch(index, 3, 180f, 400f).run {
            update(scale, x, 400f, 360f, 800f, 1f, direction)
            destination(cancelled = false)
        }
        assertNull(lift(0.5f, 180f))
        assertEquals(1, lift(0.9f, 180f))
        assertEquals(0, lift(0.8f, 340f))
        assertEquals(2, lift(0.8f, 20f))
        assertEquals(2, lift(0.8f, 340f, direction = -1))
        // The first tab has none before it.
        assertEquals(0, lift(0.8f, 340f, index = 0))
    }

    @Test
    fun `the neighbors come in when the page is held partway, not in a quick pinch`() {
        val pinch = PagePinch(1, 3, 180f, 400f)
        val quick = PageZoom()
        for (frame in 0..12) {
            pinch.update(1 - frame * 0.05f, 180f, 400f, 360f, 800f, 1f)
            quick.follow(pinch, frame / 60f)
        }
        assertEquals(0f, quick.neighbors, 0f)
        pinch.update(0.7f, 180f, 400f, 360f, 800f, 1f)
        val held = PageZoom()
        for (frame in 0..90) held.follow(pinch, frame / 60f)
        assertTrue(held.neighbors > 0.9f)
    }

    @Test
    fun `the next card of the row stands beside a page under two fingers`() {
        val row = TabRow(360f, 800f, 24f, 3, 1f)
        val page = Pose().apply {
            x = 180f
            width = 300f
        }
        row.place(2, 1f, pose)
        val aside = pose.clearanceFrom(page, 8f, isRtl = false)
        assertEquals(page.right + 8, pose.left + aside, 0.01f)
        pose.x = 360f - pose.x
        assertEquals("mirrored", aside, pose.clearanceFrom(page, 8f, isRtl = true), 0.01f)
        // Small enough, the page leaves the row alone.
        page.width = 100f
        assertEquals(0f, pose.clearanceFrom(page, 8f, isRtl = true), 0f)
    }

    @Test
    fun `what the next card of the row covers is not drawn`() {
        val row = TabRow(1280f, 800f, 24f, 40, 1f)
        val front = Pose()
        var position = 5f
        while (position <= 6f) {
            for (index in 0 until 8) {
                row.place(index, position, pose)
                row.place(index + 1, position, front)
                val hidden = pose.hiddenUnder(front, isRtl = false)
                // Its own corners start to round only under the next card, past that one's.
                if (hidden > 0f) assertTrue("card $index at $position", pose.right - hidden - pose.radius >= front.left + front.radius - 0.01f)
                val middle = pose.x
                pose.x = 1280f - pose.x
                front.x = 1280f - front.x
                assertEquals("mirrored card $index at $position", hidden, pose.hiddenUnder(front, isRtl = true), 0.01f)
                pose.x = middle
            }
            row.place(2, position, pose)
            row.place(3, position, front)
            assertTrue(pose.hiddenUnder(front, isRtl = false) > pose.width / 2)
            position += 0.25f
        }
    }

    @Test
    fun `a card nothing covers whole is drawn whole`() {
        val row = TabRow(1280f, 800f, 24f, 2, 1f)
        val front = Pose()
        row.place(0, 0f, pose)
        row.place(1, 0f, front)
        front.y += 40f
        assertEquals("the front one is dragged", 0f, pose.hiddenUnder(front, isRtl = false), 0f)
        row.place(1, 0f, front)
        front.alpha = 0.5f
        assertEquals("the front one fades", 0f, pose.hiddenUnder(front, isRtl = false), 0f)
    }

    @Test
    fun `few cards are near at once, and every card in sight is one of them`() {
        for ((width, height) in listOf(360f to 800f, 800f to 360f, 1280f to 800f)) {
            val row = TabRow(width, height, 24f, 60, 1f)
            var position = 0f
            while (position <= 59f) {
                val near = (0 until 60).filter { row.isNear(it, position) }
                assertTrue("$near at $position", near.size <= TabRow.NEAR)
                for (index in 0 until 60) {
                    row.place(index, position, pose)
                    val isInSight = pose.right > 0 && pose.left < width && !row.isBuried(index, position)
                    if (isInSight) assertTrue("card $index at $position, $width wide", index in near)
                }
                position += 0.25f
            }
        }
    }

    @Test
    fun `a page dragged by one finger stays under it`() {
        for (travel in listOf(40f, 150f, 280f, 420f)) {
            val pinch = PagePinch(1, 3, 250f, 820f, isDrag = true)
            pinch.drag(270f, 820f - travel, 402f, 874f, 1f)
            val scale = 1 - pinch.progress * PagePinch.SHRINK
            val x = 201f + pinch.shift * PagePinch.stride(scale, 402f, 1f) + (250f - 201f) * scale
            val y = 437f + pinch.verticalOffset + (820f - 437f) * scale
            assertEquals(270f, x, 0.05f)
            assertEquals(820f - travel, y, 0.05f)
        }
    }

    @Test
    fun `a tile under the finger takes the nearest place`() {
        val grid = grid(400, 800, 9)
        for (index in 0..8) {
            grid.place(index, 120f, pose)
            assertEquals(index, grid.nearest(pose.x + pose.width * 0.4f, pose.y - pose.height * 0.4f, 120f))
        }
    }

    @Test
    fun `its place pins a tile or lets it go`() {
        fun tab(isPinned: Boolean, isPrivate: Boolean = false) = TabEntry("", "", "", isPrivate, isChat = false, isPinned)
        val others = listOf(tab(true), tab(true), tab(false), tab(false))
        fun spot(nearest: Int, was: Boolean, now: Boolean) = TileSpot.at(nearest, others, tab(now), was)
        assertEquals(TileSpot(0, true), spot(0, was = false, now = false))
        assertEquals(TileSpot(1, true), spot(1, was = false, now = false))
        assertEquals(TileSpot(3, false), spot(3, was = true, now = true))
        assertEquals("an unpinned tab may stand right after them", TileSpot(2, false), spot(2, was = false, now = false))
        assertEquals("it goes on to the last place among them", TileSpot(2, true), spot(2, was = false, now = true))
        assertEquals("a pinned one is back where it was", TileSpot(2, true), spot(2, was = true, now = false))

        val mixed = listOf(tab(true), tab(true, isPrivate = true), tab(false))
        assertEquals("a private one comes after the others' pins", TileSpot(1, true), TileSpot.at(0, mixed, tab(false, isPrivate = true), false))
        assertEquals(TileSpot(1, true), TileSpot.at(2, mixed, tab(true), true))
    }
}
