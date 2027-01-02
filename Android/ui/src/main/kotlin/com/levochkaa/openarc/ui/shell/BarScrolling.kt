package com.levochkaa.openarc.ui.shell

/**
 * Turns a page's scrolling into the bar's slide: down pixel for pixel as the page moves up, and back up as it moves down
 * once it has gone [returnSlack] that way, so a finger settling does not bring the bar back.
 */
class BarScrolling(private val returnSlack: Float) {
    private var lastOffset = 0

    /** How far the page has moved in its current direction. */
    private var travel = 0f

    /** The finger, or the fling it left behind, moves the page: scripts that scroll leave the bar alone. */
    var isCarried = false
        private set
    private var lastScroll = 0L

    /** The page scrolled at [now], with a finger on it or not. */
    fun carry(isTouching: Boolean, now: Long) {
        isCarried = isTouching || isCarried && now - lastScroll < FLING_GAP_MILLIS
        lastScroll = now
    }

    /** The bar was called back: what is left of a fling moves the page alone. */
    fun letGo() {
        isCarried = false
    }

    /** Starts over, as for a newly shown page. */
    fun reset(offset: Int) {
        lastOffset = offset
        travel = 0f
        isCarried = false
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

    /** Where a bar let go at [hidden] of its way comes to rest: down from the middle on, back up whole short of it. */
    fun rest(hidden: Float): Float = if (hidden >= 0.5f) 1f else 0f

    private companion object {
        /** A fling scrolls every frame; after this long without a step it is over. */
        const val FLING_GAP_MILLIS = 200
    }
}
