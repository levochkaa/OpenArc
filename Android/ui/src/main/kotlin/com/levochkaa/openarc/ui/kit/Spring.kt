package com.levochkaa.openarc.ui.kit

import android.animation.ValueAnimator
import android.view.Choreographer
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin
import kotlin.math.sqrt

/**
 * A spring as iOS describes one: [duration] in seconds is the time of one undamped swing, which reads as the length of
 * the motion, and [bounce] 0 is critically damped. The shell's timings (docs/mobile-phone-shell.md) are in these terms.
 */
data class Spring(val duration: Float, val bounce: Float = 0f) {
    private val frequency = (2 * PI / duration).toFloat()
    private val damping = 1f - bounce.coerceIn(0f, 0.99f)

    /** The distance left and its speed, [time] seconds after starting [distance] away at [velocity]. */
    fun at(time: Float, distance: Float, velocity: Float): Pair<Float, Float> {
        val decay = exp(-damping * frequency * time)
        if (damping >= 1f) {
            val slope = velocity + frequency * distance
            return (distance + slope * time) * decay to (slope - frequency * (distance + slope * time)) * decay
        }
        val swing = frequency * sqrt(1 - damping * damping)
        val sine = (velocity + damping * frequency * distance) / swing
        val angle = swing * time
        val left = decay * (distance * cos(angle) + sine * sin(angle))
        val speed = -damping * frequency * left + decay * swing * (sine * cos(angle) - distance * sin(angle))
        return left to speed
    }

    /**
     * [velocity] as far as a critically damped spring takes it without passing its target, [distance] away: one started
     * faster than its own pace overshoots.
     */
    fun withoutOvershoot(distance: Float, velocity: Float): Float =
        if (distance >= 0) max(velocity, -frequency * distance) else min(velocity, -frequency * distance)
}

/**
 * A number moving on a spring, in the unit of whatever it drives. Retargeting keeps the speed, so a motion caught
 * midway goes on from there. With animations off in the system's settings it jumps to the end.
 */
class SpringValue(initial: Float = 0f, private val onChange: (Float) -> Unit) {
    var value = initial
        private set

    /** Per second. */
    var velocity = 0f
        private set

    var target = initial
        private set

    val isRunning: Boolean get() = frame != null

    private var frame: Choreographer.FrameCallback? = null
        set(value) {
            Motion.note(this, value != null)
            field = value
        }
    private var onEnd: (() -> Unit)? = null

    /** Moves at once, ending any motion without its callback. */
    fun snapTo(value: Float) {
        stop()
        this.value = value
        target = value
        velocity = 0f
        onChange(value)
    }

    fun animateTo(
        target: Float,
        spring: Spring,
        velocity: Float = this.velocity,
        /** How near the end counts as there: half a pixel, unless the value is a share. */
        threshold: Float = 0.5f,
        onEnd: (() -> Unit)? = null,
    ) {
        stop()
        this.target = target
        this.onEnd = onEnd
        if (!Motion.isOn || (value == target && velocity == 0f)) {
            value = target
            this.velocity = 0f
            onChange(target)
            finish()
            return
        }
        this.velocity = velocity
        val distance = value - target
        var start = 0L
        val callback = object : Choreographer.FrameCallback {
            override fun doFrame(now: Long) {
                // Stopped by another callback of this very frame, which is too late to take this one back.
                if (frame !== this) return
                // The first frame already moves, one frame's worth, so nothing waits on a still picture.
                if (start == 0L) start = now - FRAME
                val (left, speed) = spring.at((now - start) / 1e9f / Motion.scale, distance, velocity)
                this@SpringValue.velocity = speed
                // Motion can be turned off midway, by the very switch that is moving: then the time above is no number.
                if (!Motion.isOn || abs(left) < threshold && abs(speed) < threshold * 20) {
                    frame = null
                    value = target
                    this@SpringValue.velocity = 0f
                    onChange(target)
                    finish()
                } else {
                    value = target + left
                    Choreographer.getInstance().postFrameCallback(this)
                    onChange(value)
                }
            }
        }
        frame = callback
        Choreographer.getInstance().postFrameCallback(callback)
    }

    /** Stops where it is, dropping the end callback. */
    fun stop() {
        frame?.let(Choreographer.getInstance()::removeFrameCallback)
        frame = null
        onEnd = null
    }

    private fun finish() {
        val callback = onEnd
        onEnd = null
        callback?.invoke()
    }

    private companion object {
        const val FRAME = 8_333_333L
    }
}

object Motion {
    /** The person's own choice in Settings to have no motion, whatever the system says. */
    var isReduced = false

    /** The system's animator duration scale; 0 is "remove animations". */
    val scale: Float get() = if (isReduced) 0f else SystemMotion.durationScale

    private val moving = HashSet<Any>()

    /** Whether anything of the interface is on its way: a check's finger waits for it, as a person's does. */
    val isRunning: Boolean get() = moving.isNotEmpty()

    fun note(motion: Any, isRunning: Boolean) {
        if (isRunning) moving += motion else moving -= motion
    }

    val isOn: Boolean get() = ValueAnimator.areAnimatorsEnabled() && scale > 0f

    /** What a finger moves past an edge shows: about half at first and less with every pixel, never past [limit]. */
    fun rubberBand(distance: Float, limit: Float): Float = (1 - 1 / (distance * 0.55f / limit + 1)) * limit
}
