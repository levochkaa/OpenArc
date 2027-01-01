package com.levochkaa.openarc.ui.kit

import android.graphics.Canvas
import android.graphics.HardwareBufferRenderer
import android.graphics.RenderNode
import android.hardware.HardwareBuffer
import android.os.Build
import android.view.View
import androidx.annotation.RequiresApi

/**
 * Draws [scenes] once where nobody sees them. The graphics processor's driver makes a program for each new kind of
 * drawing the first time it comes up, all of them again after an update of the app; made during a motion, they hold up its
 * frames. The system draws every window of a process and this in one place, so what is made here is there for the window.
 *
 * Making a program holds up the window's next frame too, so the scenes come one by one, and only while nothing moves.
 *
 * Before Android 14 only a window's kind of surface can be drawn to, whose buffers the main thread might wait for.
 */
@RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
internal class Rehearsal(private val view: View, private val scenes: List<(Canvas) -> Unit>, private val mayDraw: () -> Boolean) {
    private val buffer = HardwareBuffer.create(
        WIDTH, HEIGHT, HardwareBuffer.RGBA_8888, 1, HardwareBuffer.USAGE_GPU_COLOR_OUTPUT or HardwareBuffer.USAGE_GPU_SAMPLED_IMAGE,
    )
    private val root = RenderNode("rehearsal").apply { setPosition(0, 0, WIDTH, HEIGHT) }
    private val renderer = HardwareBufferRenderer(buffer).apply { setContentRoot(root) }
    private var next = 0
    private val step = Runnable(::drawNext)

    fun start() {
        view.postDelayed(step, PAUSE)
    }

    /** What it stands for is about to be drawn in earnest, or the window is gone. */
    fun end() {
        if (next > scenes.size) return
        next = scenes.size + 1
        view.removeCallbacks(step)
        renderer.close()
        buffer.close()
    }

    private fun drawNext() {
        if (next >= scenes.size) return end()
        if (mayDraw() && !Motion.isRunning) {
            val canvas = root.beginRecording()
            try {
                scenes[next](canvas)
            } finally {
                root.endRecording()
            }
            next++
            renderer.obtainRenderRequest().draw(Runnable::run) { it.fence.close() }
        }
        view.postDelayed(step, PAUSE)
    }

    companion object {
        const val WIDTH = 540
        const val HEIGHT = 1080

        /** Room for the window's own frames between two scenes, in milliseconds. */
        private const val PAUSE = 100L
    }
}
