package com.levochkaa.openarc.ui.kit

import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View

/**
 * How a control answers a finger: it shrinks to [scale] on a spring of [down] seconds and is back in 0.1, and a finger
 * that stays 0.12 s gets a light tap, so a quick tap gets none. Works with `isClickable` and long clicks.
 */
class PressFeedback(private val view: View, private val scale: Float, private val down: Float = 0.1f) : View.OnTouchListener {
    private val size = SpringValue(1f) {
        view.scaleX = it
        view.scaleY = it
    }
    private val tick = Runnable { Haptics.light(view) }

    init {
        view.setOnTouchListener(this)
    }

    @Suppress("ClickableViewAccessibility") // The view's own onTouchEvent still runs and performs the click.
    override fun onTouch(touched: View, event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                size.animateTo(scale, Spring(down), threshold = 0.001f)
                view.postDelayed(tick, 120)
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> release()
            MotionEvent.ACTION_MOVE ->
                if (event.x < 0 || event.y < 0 || event.x > view.width || event.y > view.height) release()
        }
        return false
    }

    fun release() {
        view.removeCallbacks(tick)
        if (size.target != 1f) size.animateTo(1f, Spring(0.1f), threshold = 0.001f)
    }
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
