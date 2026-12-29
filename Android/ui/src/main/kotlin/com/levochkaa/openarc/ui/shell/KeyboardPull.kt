package com.levochkaa.openarc.ui.shell

import android.animation.Animator
import android.graphics.Insets
import android.os.Build
import android.os.CancellationSignal
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsAnimationControlListener
import android.view.WindowInsetsAnimationController
import androidx.annotation.RequiresApi
import com.levochkaa.openarc.ui.kit.Curves
import com.levochkaa.openarc.ui.kit.animate
import kotlin.math.roundToInt

/**
 * The finger that drags search down takes the keyboard along once it reaches it. Android gives a keyboard to an app's
 * finger since version 11; on an older one the keyboard stands until the finger lets go.
 */
internal class KeyboardPull(private val view: View) {
    /** A finger or its release moves the keyboard, so nobody else may show or hide it. */
    var isActive = false
        private set
    private var hold: Any? = null

    /** The finger is at [y] of the window, and the keyboard's top was at [top] before it came. */
    fun drag(y: Float, top: Int) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
        if (!isActive) {
            if (y <= top || top >= view.height) return
            isActive = true
            hold = Hold().also { it.start() }
        }
        (hold as Hold).move((view.height - y).roundToInt())
    }

    /** The finger let go: the keyboard goes the rest of its way, down or back up. */
    fun release(hides: Boolean, onEnd: () -> Unit = {}) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R || !isActive) return onEnd()
        (hold as Hold).release(hides, onEnd)
    }

    /** What the release began is over at once: the keyboard may be asked for again. */
    fun finish() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) (hold as Hold?)?.finish()
    }

    @RequiresApi(Build.VERSION_CODES.R)
    private inner class Hold : WindowInsetsAnimationControlListener {
        private var controller: WindowInsetsAnimationController? = null
        private var height = Int.MAX_VALUE
        private var hides: Boolean? = null
        private var onEnd = {}
        private var settling: Animator? = null
        private val request = CancellationSignal()

        fun start() {
            val insets = view.windowInsetsController ?: return ended()
            insets.controlWindowInsetsAnimation(WindowInsets.Type.ime(), -1, null, request, this)
        }

        fun move(height: Int) {
            this.height = height
            val controller = controller?.takeIf { it.isReady } ?: return
            val shown = controller.shownStateInsets.bottom
            val bottom = height.coerceIn(0, shown)
            controller.setInsetsAndAlpha(Insets.of(0, 0, 0, bottom), 1f, if (shown == 0) 0f else 1 - bottom.toFloat() / shown)
        }

        fun release(hides: Boolean, onEnd: () -> Unit) {
            this.hides = hides
            this.onEnd = onEnd
            if (controller != null) settle(hides)
        }

        fun finish() {
            val hides = hides ?: return
            settling?.cancel()
            val controller = controller?.takeIf { it.isReady } ?: return request.cancel()
            controller.finish(!hides)
        }

        private fun settle(hides: Boolean) {
            val controller = controller ?: return
            val from = controller.currentInsets.bottom
            val to = if (hides) 0 else controller.shownStateInsets.bottom
            settling = animate(0.2f, Curves.easeOut, onEnd = { if (controller.isReady) controller.finish(!hides) }) {
                move((from + (to - from) * it).roundToInt())
            }
        }

        override fun onReady(controller: WindowInsetsAnimationController, types: Int) {
            this.controller = controller
            move(height)
            hides?.let(::settle)
        }

        override fun onFinished(controller: WindowInsetsAnimationController) = ended()

        override fun onCancelled(controller: WindowInsetsAnimationController?) = ended()

        private fun ended() {
            if (hold !== this) return
            hold = null
            isActive = false
            onEnd()
        }
    }
}
