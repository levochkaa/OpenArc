package com.levochkaa.openarc.ui.kit

import android.animation.Animator
import android.animation.AnimatorListenerAdapter
import android.animation.TimeInterpolator
import android.animation.ValueAnimator
import android.view.animation.LinearInterpolator
import android.view.animation.PathInterpolator

object Curves {
    val linear: TimeInterpolator = LinearInterpolator()
    val easeIn: TimeInterpolator = PathInterpolator(0.42f, 0f, 1f, 1f)
    val easeOut: TimeInterpolator = PathInterpolator(0f, 0f, 0.58f, 1f)
    val easeInOut: TimeInterpolator = PathInterpolator(0.42f, 0f, 0.58f, 1f)

    fun cubic(x1: Float, y1: Float, x2: Float, y2: Float): TimeInterpolator = PathInterpolator(x1, y1, x2, y2)
}

/** Runs [onChange] from 0 to 1 over [seconds]. The end runs once, also when animations are off, but not when cancelled. */
fun animate(
    seconds: Float,
    curve: TimeInterpolator = Curves.easeInOut,
    delay: Float = 0f,
    onEnd: (() -> Unit)? = null,
    onChange: (Float) -> Unit,
): Animator = ValueAnimator.ofFloat(0f, 1f).apply {
    duration = if (Motion.isReduced) 0 else (seconds * 1000).toLong()
    startDelay = if (Motion.isReduced) 0 else (delay * 1000).toLong()
    interpolator = curve
    addUpdateListener { onChange(it.animatedValue as Float) }
    addListener(object : AnimatorListenerAdapter() {
        private var isCancelled = false

        override fun onAnimationStart(animation: Animator) = Motion.note(animation, true)

        override fun onAnimationCancel(animation: Animator) {
            isCancelled = true
        }

        override fun onAnimationEnd(animation: Animator) {
            Motion.note(animation, false)
            if (!isCancelled) onEnd?.invoke()
        }
    })
    start()
}
