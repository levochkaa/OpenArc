package com.levochkaa.openarc.ui.switcher

import android.view.Choreographer
import com.levochkaa.openarc.ui.kit.Motion
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import kotlin.math.abs
import kotlin.math.exp

/** An offset that scrolls as iOS does: it follows the finger, gives less past its ends, coasts and bounces back. Pixels. */
class Scroll(private val onChange: () -> Unit) {
    var offset = 0f
        private set

    /** The end; the start is 0. */
    var max = 0f

    /** The view's length along the scroll, which a pull past an end never reaches. */
    var viewport = 1f

    val isMoving: Boolean get() = frame != null || bounce.isRunning

    /** Per second. */
    val velocity: Float
        get() = if (bounce.isRunning) bounce.velocity else speed

    /** What the finger asks for, before the ends give. */
    private var pulled = 0f
    private var speed = 0f
    private var frame: Choreographer.FrameCallback? = null
        set(value) {
            Motion.note(this, value != null)
            field = value
        }
    private val bounce = SpringValue { move(it) }

    fun jumpTo(offset: Float) {
        stop()
        this.offset = offset
    }

    fun stop() {
        frame?.let(Choreographer.getInstance()::removeFrameCallback)
        frame = null
        speed = 0f
        bounce.stop()
    }

    fun beginDrag() {
        stop()
        pulled = when {
            offset < 0 -> -unband(-offset)
            offset > max -> max + unband(offset - max)
            else -> offset
        }
    }

    fun drag(by: Float) {
        pulled += by
        move(
            when {
                pulled < 0 -> -Motion.rubberBand(-pulled, viewport)
                pulled > max -> max + Motion.rubberBand(pulled - max, viewport)
                else -> pulled
            },
        )
    }

    /** Coasts from [velocity] pixels a second, as `UIScrollView` does at its normal rate. */
    fun fling(velocity: Float) {
        stop()
        if (bounceIfPast(velocity)) return
        if (abs(velocity) < 20) return
        val from = offset
        run { time ->
            val left = exp(-COAST * time)
            speed = velocity * left
            val next = from + velocity / COAST * (1 - left)
            if (next < 0 || next > max) {
                val hit = speed
                move(next.coerceIn(0f, max))
                stop()
                bounce.snapTo(offset)
                bounce.animateTo(offset, BOUNCE, hit)
                false
            } else {
                move(next)
                abs(speed) >= 8
            }
        }
    }

    /** Closes in on [target], covering the same share of what is left each frame, whatever the finger's speed was. */
    fun settle(target: Float) {
        stop()
        val from = offset
        run { time ->
            val left = (from - target) * exp(-SETTLE * time)
            speed = -SETTLE * left
            move(if (abs(left) < 0.5f) target else target + left)
            offset != target
        }
    }

    /** From past an end, back to it. */
    fun bounceIfPast(velocity: Float): Boolean {
        if (offset in 0f..max) return false
        stop()
        val edge = offset.coerceIn(0f, max)
        bounce.snapTo(offset)
        bounce.animateTo(edge, BOUNCE, velocity)
        return true
    }

    private fun run(step: (Float) -> Boolean) {
        var start = 0L
        val callback = object : Choreographer.FrameCallback {
            override fun doFrame(now: Long) {
                if (start == 0L) start = now - 8_333_333L
                if (step((now - start) / 1e9f)) {
                    if (frame === this) Choreographer.getInstance().postFrameCallback(this)
                } else if (frame === this) {
                    frame = null
                    speed = 0f
                }
            }
        }
        frame = callback
        Choreographer.getInstance().postFrameCallback(callback)
    }

    private fun move(offset: Float) {
        this.offset = offset
        onChange()
    }

    private fun unband(shown: Float): Float = (1 / (1 - (shown / viewport).coerceAtMost(0.99f)) - 1) * viewport / 0.55f

    private companion object {
        /** `UIScrollView.DecelerationRate.normal`, 0.998 a millisecond, as a rate per second. */
        const val COAST = 2.002f
        const val SETTLE = 10.7f
        val BOUNCE = Spring(0.45f)
    }
}
