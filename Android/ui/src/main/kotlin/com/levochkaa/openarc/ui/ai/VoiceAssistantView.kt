package com.levochkaa.openarc.ui.ai

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.PorterDuff
import android.graphics.PorterDuffXfermode
import android.graphics.RadialGradient
import android.graphics.Shader
import android.os.SystemClock
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.TextView
import androidx.core.view.ViewCompat
import androidx.core.view.isVisible
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.data.ai.AiFailure
import com.levochkaa.openarc.data.ai.AiPage
import com.levochkaa.openarc.data.ai.VoiceAssistant
import com.levochkaa.openarc.ui.kit.blockTouches
import com.levochkaa.openarc.ui.kit.centered
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.Curves
import com.levochkaa.openarc.ui.kit.Motion
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.WindowEdges
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.font
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.isRtl
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.window
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sin

/**
 * The voice assistant over the window: the screen dims, a blue to red glow rises from the bottom, the words show above
 * a capsule of bars that move with the voice. A tap anywhere ends it.
 */
@SuppressLint("ViewConstructor")
class VoiceAssistantView(context: Context, private val shell: Shell) : FrameLayout(context) {
    /** It ended by itself, by a tap or by handing a search over. */
    var onFinished: (() -> Unit)? = null

    private val assistant: VoiceAssistant = shell.services.ai.voiceAssistant()
    private val dim = View(context).apply { setBackgroundColor(0xBF1D1D1D.toInt()) }
    private val glow = Glow(context)
    private val label = TextView(context).apply {
        font(23f, 500)
        setTextColor(0xE6E0C7F0.toInt())
        centered()
        text = context.getString(R.string.oa_hi_how_can_i_help)
        accessibilityLiveRegion = ACCESSIBILITY_LIVE_REGION_POLITE
    }
    private val bars = Bars(context)

    /** Beside the bars from an answer until the next question. */
    private val report = context.reportButton().apply { isVisible = false }
    private var edges = WindowEdges()
    private var isOver = false
    private val rise = SpringValue(0f) {
        dim.alpha = it
        glow.alpha = it
        glow.translationY = (1 - it) * height * 0.2f
    }
    private val leaving = object : DefaultLifecycleObserver {
        override fun onStop(owner: LifecycleOwner) = end()
    }

    init {
        blockTouches()
        contentDescription = context.getString(R.string.oa_voice_search)
        ViewCompat.setAccessibilityPaneTitle(this, contentDescription)
        addView(dim, frame())
        addView(glow)
        addView(label)
        addView(bars)
        addView(report)
        for (child in listOf(dim, glow, label, bars)) child.alpha = 0f
        setOnClickListener { end() }
        context.window.onEdges(this) {
            edges = it
            requestLayout()
        }
    }

    /** Asks for the microphone if it must, comes in and listens. [page] is the page on screen, null for none. */
    fun start(page: Tab?) {
        // Later, as it can end at once and the caller is still setting up.
        post { if (!isOver) begin(page) }
    }

    private fun begin(page: Tab?) {
        if (!assistant.isAvailable()) {
            shell.toast(context.getString(R.string.oa_speech_recognition_isnt_available_on_this_phone), "mic")
            return end()
        }
        Microphone.request(context) { isAllowed ->
            if (isOver) return@request
            if (!isAllowed) return@request end()
            context.activity.lifecycle.addObserver(leaving)
            appear()
            if (page == null) return@request listen(null)
            shell.workspace.engine.readableText(page.pageId, PAGE_LIMIT) { text ->
                listen(AiPage(page.title, page.url, text.orEmpty(), page.isPrivate))
            }
        }
    }

    private fun listen(page: AiPage?) {
        if (isOver) return
        val apology = context.getString(R.string.oa_sorry_i_cant_answer_that)
        assistant.start(page, Microphone.assistantLanguage(context, shell.services.settings), apology, object : VoiceAssistant.Listener {
            override fun onPhase(phase: VoiceAssistant.Phase) {
                bars.phase = phase
                if (phase == VoiceAssistant.Phase.THINKING) report.isVisible = false
                // The words being heard are the person's own; a screen reader says only the answer.
                val isAnswer = phase == VoiceAssistant.Phase.SPEAKING
                label.accessibilityLiveRegion = if (isAnswer) ACCESSIBILITY_LIVE_REGION_NONE else ACCESSIBILITY_LIVE_REGION_POLITE
            }

            override fun onText(text: String) {
                label.text = text
            }

            override fun onAnswer(text: String, answeredBy: String) {
                report.isVisible = true
                report.setOnClickListener {
                    // Nothing listens or talks while the person writes.
                    end()
                    ReportScreen.show(context, shell, text, answeredBy)
                }
            }

            override fun onLevel(level: Float) = bars.hear(level)

            override fun onSearch(question: String) {
                end()
                // What was asked over a private tab stays out of the history too.
                val isPrivate = shell.workspace.state.value.selectedTab?.isPrivate == true
                shell.workspace.submitInNewTab(question, isPrivate)
            }

            override fun onFinish(failure: AiFailure?) {
                end()
                failure?.let { shell.toast(dictationFailure(context, it), "mic") }
            }
        })
    }

    private fun appear() {
        post { rise.animateTo(1f, Spring(0.3f)) }
        animate(0.2f, Curves.easeOut, delay = 0.1f) {
            if (isOver) return@animate
            label.alpha = it
            bars.alpha = it
        }
    }

    private fun end() {
        if (isOver) return
        dismiss()
        onFinished?.invoke()
    }

    /** Fades out and removes itself. */
    fun dismiss() {
        if (isOver) return
        isOver = true
        assistant.stop()
        context.activity.lifecycle.removeObserver(leaving)
        rise.stop()
        animate(0.2f, Curves.easeOut, onEnd = { (parent as? ViewGroup)?.removeView(this) }) {
            alpha = 1 - it
            glow.translationY = it * height * 0.2f
        }
    }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        super.onMeasure(widthSpec, heightSpec)
        val wide = min(edges.columnEnd(measuredWidth) - edges.bars.left - dp(48), dp(420))
        label.measure(exactly(wide), MeasureSpec.makeMeasureSpec(max(0, wordsBottom() - edges.bars.top - dp(16)), MeasureSpec.AT_MOST))
        bars.measure(exactly(dp(181)), exactly(dp(39)))
        report.measure(exactly(dp(48)), exactly(dp(48)))
        glow.measure(exactly(measuredWidth), exactly(measuredHeight / 2))
    }

    /** One line sits 121 dp above the bottom; more grow upward from its bottom. */
    private fun wordsBottom() = measuredHeight - lift() - dp(121) + label.lineHeight / 2

    /** A tall navigation bar raises the capsule clear of it. */
    private fun lift() = max(0, edges.bars.bottom - dp(34))

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        dim.layout(0, 0, width, height)
        glow.layout(0, height - glow.measuredHeight, width, height)
        val middle = (edges.bars.left + edges.columnEnd(width)) / 2
        val words = wordsBottom()
        label.layout(middle - label.measuredWidth / 2, words - label.measuredHeight, middle + label.measuredWidth / 2, words)
        val capsuleTop = height - lift() - dp(62.5f).toInt() - bars.measuredHeight / 2
        bars.layout(middle - bars.measuredWidth / 2, capsuleTop, middle + bars.measuredWidth / 2, capsuleTop + bars.measuredHeight)
        val gap = bars.measuredWidth / 2 + dp(12)
        val reportLeft = if (isRtl) max(edges.bars.left, middle - gap - dp(48)) else min(middle + gap, edges.columnEnd(width) - dp(48))
        val reportTop = capsuleTop + (bars.measuredHeight - dp(48)) / 2
        report.layout(reportLeft, reportTop, reportLeft + dp(48), reportTop + dp(48))
    }

    private fun exactly(size: Int) = MeasureSpec.makeMeasureSpec(max(0, size), MeasureSpec.EXACTLY)

    private companion object {
        /** A spoken question needs no more, and the on-device model reads no more. */
        const val PAGE_LIMIT = 6000
    }
}

private class Bars(context: Context) : View(context) {
    var phase = VoiceAssistant.Phase.LISTENING
        set(value) {
            field = value
            if (value != VoiceAssistant.Phase.LISTENING) level = 0f
        }
    private var level = 0f
    private var drawnAt = 0L
    private val start = SystemClock.uptimeMillis()
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0xD9FFFFFF.toInt() }

    init {
        background = rounded(0x2B000000, dp(19.5f))
    }

    /** Rises at once, falls back gently. */
    fun hear(level: Float) {
        this.level = max(level, this.level * 0.85f)
    }

    override fun onDraw(canvas: Canvas) {
        val now = SystemClock.uptimeMillis()
        level *= 0.92f.pow(min(100, now - drawnAt) / 16.7f)
        drawnAt = now
        val first = width / 2f - (COUNT - 1) / 2f * dp(13.4f)
        for (index in 0 until COUNT) {
            val height = dp(barHeight(index, COUNT, phase, level, if (Motion.isOn) (now - start) / 1000f else 0f))
            val x = first + index * dp(13.4f)
            canvas.drawRoundRect(
                x - dp(1.5f), (this.height - height) / 2, x + dp(1.5f), (this.height + height) / 2, dp(1.5f), dp(1.5f), paint,
            )
        }
        postInvalidateOnAnimation()
    }

    private companion object {
        const val COUNT = 11
    }
}

/**
 * A bar's height in dp: dots at rest; listening, the voice raises the middle ones most; thinking, a wave runs across;
 * speaking, they all pulse.
 */
internal fun barHeight(index: Int, count: Int, phase: VoiceAssistant.Phase, level: Float, time: Float): Float {
    val middle = (count - 1) / 2f
    val nearness = 1 - abs(index - middle) / max(middle, 1f)
    val wobble = (sin(time * 9 + index * 1.7f) + 1) / 2
    val share = when (phase) {
        VoiceAssistant.Phase.LISTENING -> level * (0.35f + 0.65f * nearness) * (0.6f + 0.4f * wobble)
        VoiceAssistant.Phase.THINKING -> ((sin(time * 6 - index * 0.7f) + 1) / 2).pow(3) * 0.6f
        VoiceAssistant.Phase.SPEAKING -> (0.3f + 0.7f * nearness) * (0.25f + 0.75f * wobble)
    }
    return 3 + 13 * share.coerceIn(0f, 1f)
}

/** Deep blue over most of it, violet above the middle and crimson at the right edge, fading out upward. */
private class Glow(context: Context) : View(context) {
    private class Blob(val color: Int, val x: Float, val y: Float, val width: Float, val height: Float)

    /** Middles and radii as shares of the glow's size; later blobs lie over earlier ones. */
    private val blobs = listOf(
        Blob(0x7600DE, 0.466f, 0.223f, 0.491f, 0.566f),
        Blob(0x000086, 0.204f, 0.639f, 1.429f, 0.935f),
        Blob(0x8C002E, 1.076f, 0.572f, 0.769f, 0.603f),
    )
    private var paints = emptyList<Paint>()
    private val fade = Paint().apply { xfermode = PorterDuffXfermode(PorterDuff.Mode.DST_IN) }

    init {
        // The fade cuts only what this view draws.
        setLayerType(LAYER_TYPE_HARDWARE, null)
    }

    override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) {
        if (width == 0 || height == 0) return
        paints = blobs.map { blob ->
            Paint(Paint.DITHER_FLAG).apply {
                shader = RadialGradient(
                    0f, 0f, 1f,
                    intArrayOf(0xFF000000.toInt() or blob.color, 0x99000000.toInt() or blob.color, blob.color),
                    floatArrayOf(0f, 0.45f, 1f), Shader.TileMode.CLAMP,
                ).apply {
                    setLocalMatrix(
                        Matrix().apply {
                            setScale(blob.width * width, blob.height * height)
                            postTranslate(blob.x * width, blob.y * height)
                        },
                    )
                }
            }
        }
        fade.shader = LinearGradient(
            0f, 0f, 0f, height * 0.356f, 0, 0xFF000000.toInt(), Shader.TileMode.CLAMP,
        )
    }

    override fun onDraw(canvas: Canvas) {
        // The dimmed screen's color under the blobs, so the page does not show through.
        canvas.drawColor(0xFF1A1A1C.toInt())
        for (paint in paints) canvas.drawPaint(paint)
        canvas.drawPaint(fade)
    }
}
