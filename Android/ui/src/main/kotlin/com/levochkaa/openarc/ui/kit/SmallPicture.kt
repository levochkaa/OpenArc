package com.levochkaa.openarc.ui.kit

import android.graphics.Canvas
import android.graphics.RenderEffect
import android.graphics.RenderNode
import android.os.Build
import androidx.annotation.RequiresApi
import androidx.core.graphics.withScale

/**
 * A picture kept as small as its blur allows: nothing sharp is left to lose, and most of the work goes.
 *
 * It gets small half by half. Drawn at a quarter or less in one step, or left to the system, which does the same under a
 * wide blur, a picture is read only here and there: thin lines of text light up and go out as they move against it. Half
 * the size is the plain average of four pixels, so every pixel counts the same wherever it is.
 */
@RequiresApi(Build.VERSION_CODES.S)
internal class SmallPicture {
    private val node = RenderNode("small")

    /** The larger steps before [node]. */
    private var halves = emptyList<RenderNode>()

    /** How many times smaller [node] is, a power of two. */
    private var shrink = 1

    /** 0 to 1. */
    var alpha: Float
        get() = node.alpha
        set(value) {
            node.alpha = value
        }

    /** [effect] makes the blur, or what stands in for one, from a radius in the small picture's pixels. */
    fun setBlur(radius: Float, effect: (Float) -> RenderEffect) {
        val shrink = shrinkUnder(radius)
        setEffect(shrink, effect(radiusIn(radius, shrink)))
    }

    /** [effect] of its own, in the pixels of a picture [shrink] times smaller. */
    fun setEffect(shrink: Int, effect: RenderEffect) {
        this.shrink = shrink
        halves = List(maxOf(shrink.countTrailingZeroBits() - 1, 0)) { index ->
            halves.getOrNull(index) ?: RenderNode("half").apply { setUseCompositingLayer(true, null) }
        }
        node.setRenderEffect(effect)
    }

    /** Keeps what [draw] draws at full size, [width] by [height]; false when it draws nothing. */
    fun record(width: Int, height: Int, draw: (Canvas) -> Boolean): Boolean {
        // Whole pixels of the smallest picture, or its last row would be part empty.
        val across = (width + shrink - 1) / shrink
        val down = (height + shrink - 1) / shrink
        var size = shrink
        var larger: RenderNode? = null
        for (step in halves + node) {
            val source = larger
            val by = if (size > 1) 2 else 1
            size /= by
            step.setPosition(0, 0, across * size, down * size)
            val recording = step.beginRecording()
            val isDrawn = try {
                recording.scale(1f / by, 1f / by)
                if (source == null) draw(recording) else true.also { recording.drawRenderNode(source) }
            } finally {
                step.endRecording()
            }
            if (!isDrawn) return false
            larger = step
        }
        return true
    }

    /** Draws it blurred, at full size. */
    fun draw(canvas: Canvas) = canvas.withScale(shrink.toFloat(), shrink.toFloat()) { drawRenderNode(node) }

    companion object {
        /** The widest blur, as a deviation in pixels, before which the system does not make a picture smaller by itself. */
        private const val WIDEST = 4f

        /** The deviation the system makes of a radius. */
        fun deviation(radius: Float): Float = 0.57735f * radius + 0.5f

        fun shrinkUnder(radius: Float): Int {
            var shrink = 1
            while (deviation(radius) / shrink > WIDEST) shrink *= 2
            return shrink
        }

        /** The radius that blurs a picture [shrink] times smaller as [radius] does the whole one. */
        fun radiusIn(radius: Float, shrink: Int): Float =
            if (shrink == 1) radius else (deviation(radius) / shrink - 0.5f) / 0.57735f
    }
}
