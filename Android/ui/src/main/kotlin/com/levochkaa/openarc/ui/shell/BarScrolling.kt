package com.levochkaa.openarc.ui.shell

/**
 * Turns a page's scrolling into the bar's slide: down pixel for pixel as the page moves up, and back up as it moves down
 * once it has gone [returnSlack] that way, so a finger settling does not bring the bar back.
 */
class BarScrolling(private val returnSlack: Float) {
    private var lastOffset = 0

    /** How far the page has moved in its current direction. */
    private var travel = 0f

    /** Starts over, as for a newly shown page. */
    fun reset(offset: Int) {
        lastOffset = offset
        travel = 0f
    }

    /** Records the page's new offset and returns how far the bar slides down for it, up when negative. */
    fun move(offset: Int): Float {
        val delta = (offset - lastOffset).toFloat()
        lastOffset = offset
        if (delta == 0f) return 0f
        if (delta > 0 != travel > 0) travel = 0f
        travel += delta
        return if (delta > 0 || travel < -returnSlack) delta else 0f
    }
}
