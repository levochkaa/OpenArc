package com.levochkaa.openarc.ui.spaces

import com.levochkaa.openarc.ui.kit.lerp
import kotlin.math.max
import kotlin.math.min

/** Where [spaces] stand along a strip [available] long, in pixels. Those that do not fit go under More at its end. */
internal data class StripPlaces(val spaces: Int, val available: Float, val isRail: Boolean, val density: Float) {
    val overflows: Boolean

    /** How many have a place of their own. */
    val count: Int

    /** From one to the next. */
    val pitch: Float

    /** The pane's. */
    val length: Float

    init {
        val slot = (if (isRail) 50 else 54) * density
        val margin = 12 * density
        overflows = spaces * slot + margin > available
        val room = max(0f, available - margin - if (overflows) MORE * density else 0f)
        count = min(spaces, (room / slot).toInt())
        // Names lying in a row spread over a wide strip, up to the tablets' distance.
        val padding = if (isRail) margin else min(22 * density, margin + room - count * slot)
        pitch = if (isRail) slot else min(78 * density, (room + margin - padding) / max(1, count))
        length = if (count == 0) 0f else count * pitch + padding
    }

    /** What More and the gap before it take. */
    val more: Float get() = if (overflows) MORE * density else 0f

    /** The pane's start at rest: a rail stands on the strip's end, a row is in its middle. */
    val start: Float get() = (available - length - more) / if (isRail) 1 else 2

    /** The pane, the distance between its Spaces and the lens at some moment. */
    class Shape(val start: Float, val length: Float, val across: Float, val step: Float, val lensAlong: Float, val lensAcross: Float)

    /** [lift] is 0 at rest and 1 under a finger; [spread] is 1 once a held rail shows the names. */
    fun shape(lift: Float, spread: Float): Shape {
        if (!isRail) {
            val along = pitch + min(16 * density, max(0f, length - count * pitch - 8 * density))
            return Shape(start, length, HEIGHT * density, pitch, along + 12 * density * lift, (HEIGHT - 8 + 12 * lift) * density)
        }
        // A pressed rail grows a little past its end as well.
        val below = lift * lerp(if (overflows) 6f else 8.4f, if (overflows) 6f else 10.5f, spread) * density
        val pressed = 1 + 16.8f * density * lift / max(1f, length)
        val spreadLength = min(available - more + below, (count * 55 + 37) * density)
        val whole = lerp(length * pressed, spreadLength, spread)
        val across = lerp(48 * density * pressed, (80f - count).coerceIn(75f, 79f) * density, spread)
        return Shape(
            start = available - more + below - whole,
            length = whole,
            across = across,
            step = lerp(pitch * pressed, (spreadLength - 24 * density) / max(1, count), spread),
            // As long as it can be without touching a neighbor's icon or name.
            lensAlong = lerp(58f, lerp(76f, 68f, spread), lift) * density,
            lensAcross = lerp(44 * density, across + (12 + spread) * density, lift),
        )
    }

    companion object {
        /** The row's height. */
        const val HEIGHT = 62f
        private const val MORE = 60f
    }
}
