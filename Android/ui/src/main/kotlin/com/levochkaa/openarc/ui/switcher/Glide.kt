package com.levochkaa.openarc.ui.switcher

import android.animation.Animator
import android.animation.TimeInterpolator
import com.levochkaa.openarc.ui.kit.Curves
import com.levochkaa.openarc.ui.kit.Motion
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.animate

/** A share that goes from 0 to 1 once, for things that move together. */
class Glide private constructor(private val onChange: () -> Unit) {
    var share = 0f
        private set

    private var spring: SpringValue? = null
    private var animator: Animator? = null

    fun cancel() {
        spring?.stop()
        animator?.cancel()
    }

    private fun move(share: Float) {
        this.share = share
        onChange()
    }

    companion object {
        /** [velocity] is in whole ways a second. */
        fun spring(spring: Spring, velocity: Float = 0f, onChange: () -> Unit, onEnd: () -> Unit = {}) = Glide(onChange).apply {
            this.spring = SpringValue(0f, ::move).also { it.animateTo(1f, spring, velocity, threshold = 0.0005f, onEnd = onEnd) }
        }

        fun curve(
            seconds: Float, curve: TimeInterpolator = Curves.easeInOut, delay: Float = 0f, onChange: () -> Unit, onEnd: () -> Unit = {},
        ) = Glide(onChange).apply {
            if (Motion.isOn) animator = animate(seconds, curve, delay, onEnd, ::move)
            else {
                move(1f)
                onEnd()
            }
        }
    }
}
