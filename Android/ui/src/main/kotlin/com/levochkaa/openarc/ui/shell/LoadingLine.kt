package com.levochkaa.openarc.ui.shell

import android.content.Context
import android.graphics.BlendMode
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.Shader
import android.view.Choreographer
import android.view.View
import androidx.core.graphics.ColorUtils
import com.levochkaa.openarc.ui.kit.Motion
import com.levochkaa.openarc.ui.kit.dp
import kotlin.math.exp
import kotlin.math.max
import kotlin.math.min

/**
 * The page's load progress along the bar's top edge: a thin line whose head runs toward the progress, blue at the head
 * through violet to a fading lilac behind it, in a soft haze. Once the page has loaded and the head is most of the way
 * across, the line melts away from the left and fades.
 */
class LoadingLine(context: Context) : View(context) {
    private val trailLength = dp(400f)
    private val meltLength = dp(120f)
    private val lineY = dp(GLOW_ABOVE)
    private val lineHeight = dp(GLOW_ABOVE + GLOW_BELOW)
    private val matrix = Matrix()
    private val strokeShader = trail(1f)
    private val stroke = Paint().apply { shader = strokeShader }
    private val hazeShader = trail(0.32f)
    private val haze = Paint().apply { shader = hazeShader }
    private val falloff = Paint().apply {
        blendMode = BlendMode.DST_IN
        shader = LinearGradient(
            0f, 0f, 0f, lineHeight, intArrayOf(0, Color.BLACK, 0), floatArrayOf(0f, GLOW_ABOVE / (GLOW_ABOVE + GLOW_BELOW), 1f),
            Shader.TileMode.CLAMP,
        )
    }
    private val bloomShader = RadialGradient(0f, 0f, 1f, 0x594D9EFF, 0x004D9EFF, Shader.TileMode.CLAMP)
    private val bloom = Paint().apply { shader = bloomShader }
    private val meltShader = LinearGradient(0f, 0f, meltLength, 0f, 0, Color.BLACK, Shader.TileMode.CLAMP)
    private val melt = Paint().apply {
        blendMode = BlendMode.DST_IN
        shader = meltShader
    }

    private var pageId: String? = null
    private var isRunning = false
    private var isLoaded = false
    private var head = 0f
    private var velocity = 0f
    private var target = 0f
    private var tail = -meltLength
    private var finishStart = 0L
    private var lastTime = 0L
    private var isStepping = false
    private val step = Choreographer.FrameCallback(::step)

    init {
        visibility = INVISIBLE
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    /** The page is not the one that shows; the line goes on unseen. */
    var isAway = false
        set(value) {
            if (field == value) return
            field = value
            invalidate()
        }

    /** Shows [progress] for the page while it loads; another page starts the line again from the left. */
    fun update(pageId: String?, isLoading: Boolean, progress: Float) {
        if (pageId != this.pageId) {
            this.pageId = pageId
            reset()
        }
        if (isLoading) {
            if (isLoaded) reset()
            isRunning = true
            visibility = VISIBLE
            // An engine may report less after a redirect; the line never runs back.
            target = max(target, max(progress, 0.05f))
            start()
        } else if (isRunning && !isLoaded) {
            target = 1f
            isLoaded = true
            start()
        }
    }

    private fun reset() {
        isStepping = false
        Choreographer.getInstance().removeFrameCallback(step)
        isRunning = false
        isLoaded = false
        finishStart = 0
        head = 0f
        velocity = 0f
        target = 0f
        tail = -meltLength
        alpha = 1f
        visibility = INVISIBLE
    }

    private fun start() {
        if (isStepping || !isAttachedToWindow) return
        isStepping = true
        lastTime = 0
        Choreographer.getInstance().postFrameCallback(step)
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        if (isRunning) start()
    }

    override fun onDetachedFromWindow() {
        isStepping = false
        Choreographer.getInstance().removeFrameCallback(step)
        super.onDetachedFromWindow()
    }

    private fun step(now: Long) {
        if (!isStepping) return
        val time = if (lastTime == 0L) FIRST_STEP else min((now - lastTime) / 1e9f, 1 / 30f)
        lastTime = now
        val goal = target * width
        val offset = head - goal
        val decay = exp(-HEAD_STIFFNESS * time)
        val lead = velocity + HEAD_STIFFNESS * offset
        head = goal + (offset + lead * time) * decay
        velocity = (velocity - HEAD_STIFFNESS * lead * time) * decay
        if (isLoaded && finishStart == 0L && head >= width * FINISH_SHARE) finishStart = now
        if (finishStart != 0L) {
            val elapsed = (now - finishStart) / 1e9f
            val share = if (Motion.isOn) min(elapsed / FINISH_DURATION, 1f) else 1f
            // The melt sets off slowly and speeds up to the right edge.
            tail = -meltLength + (width + meltLength) * share * share
            alpha = 1 - max(0f, elapsed - FINISH_DURATION + FADE_DURATION) / FADE_DURATION
            if (share >= 1f) return reset()
        }
        invalidate()
        // A head that has caught up waits for the next report.
        if (finishStart == 0L && kotlin.math.abs(head - goal) < 0.5f && kotlin.math.abs(velocity) < 1f && !isLoaded) {
            isStepping = false
            return
        }
        Choreographer.getInstance().postFrameCallback(step)
    }

    override fun onDraw(canvas: Canvas) {
        if (isAway) return
        if (!isRunning) return
        val width = width.toFloat()
        val left = head - trailLength
        matrix.setTranslate(left, 0f)
        strokeShader.setLocalMatrix(matrix)
        hazeShader.setLocalMatrix(matrix)
        matrix.setScale(dp(24f), dp(11f))
        matrix.postTranslate(head - dp(12f), lineY - dp(1f))
        bloomShader.setLocalMatrix(matrix)
        val melts = finishStart != 0L
        if (melts) canvas.saveLayer(0f, 0f, width, lineHeight, null)
        canvas.saveLayer(0f, 0f, width, lineHeight, null)
        canvas.drawRect(max(left, 0f), 0f, min(head, width), lineHeight, haze)
        canvas.drawRect(0f, 0f, width, lineHeight, falloff)
        canvas.restore()
        val half = dp(1f)
        canvas.drawRect(max(left, 0f), lineY - half, min(head, width), lineY + half, stroke)
        canvas.drawRect(head - dp(36f), lineY - dp(12f), min(head + dp(12f), width), lineY + dp(6f), bloom)
        if (melts) {
            matrix.setTranslate(tail, 0f)
            meltShader.setLocalMatrix(matrix)
            canvas.drawRect(0f, 0f, width, lineHeight, melt)
            canvas.restore()
        }
    }

    private fun trail(alpha: Float) = LinearGradient(
        0f, 0f, trailLength, 0f,
        IntArray(TRAIL.size) { ColorUtils.setAlphaComponent(TRAIL[it], (Color.alpha(TRAIL[it]) * alpha).toInt()) },
        null, Shader.TileMode.CLAMP,
    )

    companion object {
        /** The room above and below the line the haze needs, in dp. */
        const val GLOW_ABOVE = 14f
        const val GLOW_BELOW = 6f

        private val TRAIL = intArrayOf(
            0x00CCADF2, 0xCCB88CED.toInt(), 0xFF785EDB.toInt(), 0xFF4D6BE6.toInt(), 0xFF2E9EF2.toInt(),
        )

        /** The head's spring toward the progress: critically damped, per second. */
        private const val HEAD_STIFFNESS = 13f
        private const val FINISH_SHARE = 0.93f
        private const val FINISH_DURATION = 0.72f
        private const val FADE_DURATION = 0.25f
        private const val FIRST_STEP = 1 / 120f
    }
}
