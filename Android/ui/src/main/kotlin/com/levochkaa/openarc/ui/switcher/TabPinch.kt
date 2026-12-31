package com.levochkaa.openarc.ui.switcher

import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.max
import kotlin.math.min

/** Two fingers on the page: how far it has shrunk toward its card and where it goes when they lift. */
class PagePinch(
    private val index: Int, private val count: Int, private val startX: Float, private val startY: Float,
    /** One finger drags the page up out of the floating bar's address. */
    val isDrag: Boolean = false,
) {
    /** 0: the full page, 1: its smallest. */
    var progress = 0f
        private set

    /** In pages, along the row. */
    var shift = 0f
        private set
    var lateralTravel = 0f
        private set

    /** Pixels. */
    var verticalOffset = 0f
        private set

    /** [direction] is -1 where the row runs right to left. */
    fun update(scale: Float, x: Float, y: Float, width: Float, height: Float, density: Float, direction: Int = 1) {
        progress = ((1 - scale) / SHRINK).coerceIn(0f, 1f)
        val size = 1 - progress * SHRINK
        val stride = max(1f, stride(size, width, density))
        // Only the fingers' travel asks for another tab, not where the pinch began.
        val travel = (x - startX) * direction / stride
        val atEdge = if (travel > 0) index == 0 else index == count - 1
        lateralTravel = if (atEdge) 0f else travel
        verticalOffset = y - startY + (startY - height / 2) * (1 - size)
        // The point first touched stays under the fingers.
        shift = travel + (startX - width / 2) * direction * (1 - size) / stride
    }

    /**
     * The point of the page the finger took stays under it, and the page shrinks as it goes up toward a line its top
     * hardly moves from. Past half its size it shrinks less and less, and goes on with the finger.
     */
    fun drag(x: Float, y: Float, width: Float, height: Float, density: Float, direction: Int = 1) {
        val share = max(startY - y, 0f) / max(startY - height * DRAG_LINE, 1f)
        val shrink = if (share <= 0.5f) share else 0.5f + 0.12f * (1 - exp((0.5f - share) / 0.12f))
        val size = 1 - shrink
        progress = shrink / SHRINK
        shift = (x - startX + (startX - width / 2) * shrink) * direction / max(1f, stride(size, width, density))
        verticalOffset = min(y, startY) - size * startY + (size - 1) * height / 2
    }

    /** The tab to land on; null for the switcher. */
    fun destination(cancelled: Boolean): Int? = when {
        cancelled -> index
        progress >= 0.66f -> null
        abs(lateralTravel) > 0.12f && abs(shift) > 0.42f && lateralTravel * shift > 0 -> index - if (shift > 0) 1 else -1
        progress >= 0.4f -> null
        else -> index
    }

    companion object {
        const val SHRINK = 0.68f
        private const val DRAG_LINE = 0.275f

        /** From one page's middle to the next one's, both at [scale]. */
        fun stride(scale: Float, width: Float, density: Float) = width * scale + min(28 * density, width * 0.02f)
    }
}

/**
 * What the page shows while two fingers hold it. A quick pinch goes straight to the switcher; holding the page partway or
 * moving it sideways brings the neighboring pages in.
 */
class PageZoom {
    var progress = 0f
        private set
    var shift = 0f
        private set

    /** How far the neighbors are in, 0 to 1. */
    var neighbors = 0f
        private set
    var verticalOffset = 0f
        private set

    private var lastTime = Float.NaN
    private var holdTime = Float.NaN
    private var holdDepth = 0f
    private var revealTime = Float.NaN
    private var departureTime = Float.NaN
    private var departureFrom = 0f

    /** [time] is in seconds. */
    fun follow(pinch: PagePinch, time: Float) {
        val elapsed = if (lastTime.isNaN()) 0f else max(0f, time - lastTime)
        lastTime = time
        val step = 1 - exp(-elapsed / 0.022f)
        progress += (pinch.progress - progress) * step
        shift += (pinch.shift - shift) * step
        verticalOffset += (pinch.verticalOffset - verticalOffset) * step

        if (pinch.isDrag) return
        if (pinch.progress >= 0.66f) {
            holdTime = Float.NaN
            if (!revealTime.isNaN()) {
                departureTime = time
                departureFrom = neighbors
                revealTime = Float.NaN
            }
        } else if (revealTime.isNaN()) {
            when {
                pinch.progress !in 0.24f..0.65f -> holdTime = Float.NaN
                !holdTime.isNaN() && abs(holdDepth - pinch.progress) < 0.055f -> if (time - holdTime >= 0.5f) revealTime = time
                else -> {
                    holdTime = time
                    holdDepth = pinch.progress
                }
            }
            // A pinch meant for the grid also drifts sideways, so the drift has to outrun it.
            if (abs(pinch.lateralTravel) >= max(0.04f, 0.35f * pinch.progress) && pinch.progress >= 0.12f) revealTime = time
        }
        if (!departureTime.isNaN()) {
            val t = (time - departureTime) * 32
            neighbors = departureFrom * (1 + t) * exp(-t)
            if (neighbors < 0.001f) {
                neighbors = 0f
                departureTime = Float.NaN
            }
        } else if (!revealTime.isNaN()) {
            val t = max(0f, time - revealTime) * 14
            neighbors = 1 - (1 + t) * exp(-t)
        }
    }
}
