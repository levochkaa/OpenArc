package com.levochkaa.openarc.ui.kit

import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View

/**
 * How a control answers a finger: a light tap as it comes down, and the control shrinks to [scale] on a spring of
 * [down] seconds and is back in 0.1. Works with `isClickable` and long clicks.
 */
class PressFeedback(
    private val view: View, private val scale: Float, private val down: Float = 0.1f,
    /** Takes the press, 0 to 1, in place of the view's shrinking; null where the view shrinks. */
    private val swell: () -> SpringValue? = { null },
) : View.OnTouchListener {
    private val size = SpringValue(1f) {
        view.scaleX = it
        view.scaleY = it
    }

    init {
        view.setOnTouchListener(this)
    }

    @Suppress("ClickableViewAccessibility") // The view's own onTouchEvent still runs and performs the click.
    override fun onTouch(touched: View, event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                Haptics.light(view)
                val swell = swell()
                if (swell != null) swell.animateTo(1f, Spring(0.2f), threshold = 0.001f)
                else size.animateTo(scale, Spring(down), threshold = 0.001f)
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> release()
            MotionEvent.ACTION_MOVE ->
                if (event.x < 0 || event.y < 0 || event.x > view.width || event.y > view.height) release()
        }
        return false
    }

    fun release() {
        swell()?.let { if (it.target != 0f) it.animateTo(0f, Spring(0.4f, 0.35f), threshold = 0.001f) }
        if (size.target != 1f) size.animateTo(1f, Spring(0.1f), threshold = 0.001f)
    }
}

/** A light tap as a finger comes down, for a control that lights up and does not shrink. */
@Suppress("ClickableViewAccessibility") // The view's own onTouchEvent still runs and performs the click.
fun View.tapHaptic() = setOnTouchListener { _, event ->
    if (event.actionMasked == MotionEvent.ACTION_DOWN) Haptics.light(this)
    false
}

object Haptics {
    fun light(view: View) = play(view, HapticFeedbackConstants.CLOCK_TICK)

    /** A hold did something. */
    fun medium(view: View) = play(view, HapticFeedbackConstants.LONG_PRESS)

    /** The choice under the finger changed. */
    fun selection(view: View) = play(view, HapticFeedbackConstants.CLOCK_TICK)

    private fun play(view: View, effect: Int) {
        view.performHapticFeedback(effect)
    }
}
