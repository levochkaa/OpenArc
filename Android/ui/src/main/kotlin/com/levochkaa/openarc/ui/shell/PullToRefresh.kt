package com.levochkaa.openarc.ui.shell

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.SweepGradient
import android.view.View
import androidx.core.graphics.ColorUtils
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.kit.dp
import uniffi.openarc_core.coreOverscrollDistance
import uniffi.openarc_core.coreOverscrollOffset
import kotlin.math.min

/**
 * A page pulled down past its top follows the finger almost one to one and gives harder further down, under a ring that
 * fills. Let go past the full ring, the page goes back to its top first and reloads there, so a quick reload never cuts
 * its return short.
 */
internal class PullToRefresh(private val ring: RefreshRing, private val move: (Float) -> Unit, private val reload: () -> Unit) {
    private val density = ring.resources.displayMetrics.density

    /** Set from a release past the ring until the reload: the ring stays hidden. */
    private var isReleased = false

    /** The finger's travel a page caught on its way back already had. */
    private var caught = 0f
    private var isPulling = false
    private val offset = SpringValue(0f) {
        move(it)
        if (!isReleased) ring.setPull(it / density)
    }

    fun pull(distance: Float, released: Boolean, isPageDark: Boolean) {
        if (!isPulling) {
            if (released) return
            isPulling = true
            ring.color = if (isPageDark) 0xE6FFFFFF.toInt() else 0xFF737373.toInt()
            caught = coreOverscrollDistance((offset.value / density).toDouble(), DIMENSION, 1.0).toFloat()
            isReleased = false
        }
        val travel = distance / density + caught
        val stretch = coreOverscrollOffset(travel.toDouble(), DIMENSION, 1.0).toFloat()
        if (!released) return offset.snapTo(stretch * density)
        isPulling = false
        val reloads = distance > 0 && stretch >= RefreshRing.FULL
        if (reloads) {
            isReleased = true
            ring.fadeOut()
        }
        offset.animateTo(0f, Spring(0.5f), velocity = 0f) {
            if (reloads) reload()
            isReleased = false
        }
    }

    /** Another page: this one's pull is over. */
    fun reset() {
        isPulling = false
        isReleased = false
        if (offset.value != 0f || offset.isRunning) offset.snapTo(0f)
    }

    private companion object {
        /** A pull never reaches this many dp. */
        const val DIMENSION = 850.0
    }
}

/** A spinning ring with a fading tail at the page's top. */
class RefreshRing(context: Context) : View(context) {
    var top = 0f
    private var progress = 0f
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = dp(2.5f)
        strokeCap = Paint.Cap.ROUND
    }
    private val radius = dp(DIAMETER / 2 - 1.25f)
    private val box = RectF(-radius, -radius, radius, radius)

    var color = Color.WHITE
        set(value) {
            field = value
            // The tail starts a little before the arc, so its round end does not wrap into the bright one.
            paint.shader = SweepGradient(
                0f, 0f, intArrayOf(ColorUtils.setAlphaComponent(value, 0), value, value), floatArrayOf(0f, ARC, 1f),
            ).apply { setLocalMatrix(Matrix().apply { setRotate(-6f) }) }
        }

    init {
        alpha = 0f
        color = Color.WHITE
    }

    /** [pull] in dp. */
    internal fun setPull(pull: Float) {
        progress = progress(pull)
        alpha = min(progress * 3, 1f)
        if (progress > 0) invalidate()
    }

    fun fadeOut() {
        val from = alpha
        animate(0.12f) { alpha = from * (1 - it) }
    }

    override fun onDraw(canvas: Canvas) {
        if (progress <= 0f || alpha <= 0f) return
        canvas.translate(width / 2f, top + dp(21f))
        canvas.rotate((android.os.SystemClock.uptimeMillis() % TURN) * 360f / TURN - 90)
        canvas.drawArc(box, 0f, 360 * ARC * progress, false, paint)
        postInvalidateOnAnimation()
    }

    companion object {
        /** The ring starts to show here and is whole there, in dp. */
        private const val START = 90f
        const val FULL = 150f
        private const val DIAMETER = 26f
        private const val ARC = 0.85f
        private const val TURN = 900L

        internal fun progress(pull: Float) = ((pull - START) / (FULL - START)).coerceIn(0f, 1f)
    }
}
