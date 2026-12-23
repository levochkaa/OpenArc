package com.levochkaa.openarc.ui.onboarding

import android.animation.Animator
import android.animation.TimeInterpolator
import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.view.View
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.Motion
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.kit.dp
import kotlin.math.PI
import kotlin.math.min
import kotlin.math.sin

/** The moves the welcome teaches, [seconds] long; [still] is the moment that tells the most where nothing may move. */
internal enum class Move(val title: Int, val seconds: Float, val still: Float) {
    SWITCH(R.string.oa_swipe_the_bar_to_switch_tabs, 2.6f, 0.42f),
    SEARCH(R.string.oa_swipe_up_to_search, 2.8f, 0.5f),
    TABS(R.string.oa_tap_the_stack_to_see_every_tab, 4.2f, 0.66f),
    BACK(R.string.oa_back_from_anywhere, 2.6f, 0.45f),
}

/** A small phone where a finger makes the moves one after another, each picked move over and over. */
@SuppressLint("ViewConstructor")
internal class MovesDemo(context: Context, private val onMove: (Move) -> Unit) : View(context) {
    private var move = Move.SWITCH
    private var time = 0f
    private var animator: Animator? = null
    private var isPicked = false

    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val line = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    private val screen = RectF()
    private val rect = RectF()
    private val outline = Path()

    /** A hundredth of the phone's width. */
    private var unit = 1f

    init {
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    fun pick(move: Move) {
        isPicked = true
        play(move)
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        play(move)
    }

    override fun onDetachedFromWindow() {
        super.onDetachedFromWindow()
        animator?.cancel()
    }

    private fun play(move: Move) {
        animator?.cancel()
        this.move = move
        onMove(move)
        time = move.still
        invalidate()
        if (!Motion.isOn) return
        animator = animate(move.seconds, TimeInterpolator { it }, onEnd = {
            play(if (isPicked) move else Move.entries[(move.ordinal + 1) % Move.entries.size])
        }) {
            time = it
            invalidate()
        }
    }

    override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) {
        val phone = min(height / HEIGHT, width.toFloat())
        unit = phone / 100
        screen.set((width - phone) / 2, 0f, (width + phone) / 2, phone * HEIGHT)
        screen.inset(dp(1.5f), dp(1.5f))
        outline.rewind()
        outline.addRoundRect(screen, 13 * unit, 13 * unit, Path.Direction.CW)
    }

    override fun onDraw(canvas: Canvas) {
        canvas.save()
        canvas.clipPath(outline)
        fill.color = Brand.BLUE
        canvas.drawRect(screen, fill)
        when (move) {
            Move.SWITCH -> drawSwitch(canvas)
            Move.SEARCH -> drawSearch(canvas)
            Move.TABS -> drawTabs(canvas)
            Move.BACK -> drawBack(canvas)
        }
        canvas.restore()
        line.color = Brand.INK
        line.strokeWidth = dp(2.5f)
        canvas.drawPath(outline, line)
    }

    // The moves

    private fun drawSwitch(canvas: Canvas) {
        val way = part(0.2f, 0.62f) * 106
        page(canvas, 0, -way)
        page(canvas, 1, 106 - way)
        bar(canvas)
        finger(canvas, 78 - 58 * part(0.2f, 0.56f), BAR + 8, 0.06f, 0.16f, 0.6f, 0.7f)
    }

    private fun drawSearch(canvas: Canvas) {
        page(canvas, 0, 0f)
        bar(canvas)
        val up = part(0.24f, 0.58f) - part(0.88f, 1f)
        val top = 186 - 132 * up
        if (up > 0) {
            shape(canvas, 0f, top, 100f, 190f, 9f, Brand.PAPER)
            shape(canvas, 8f, top + 9, 92f, top + 24, 7.5f, Brand.TILE)
            line.color = Brand.MUTED
            line.strokeWidth = 1.6f * unit
            circle(canvas, 17f, top + 16, 2.8f, line)
            canvas.drawLine(x(19.2f), y(top + 18.2f), x(21.4f), y(top + 20.4f), line)
            for (row in 0 until 4) {
                circle(canvas, 14f, top + 38 + row * 15, 4f, fill(Brand.TILE))
                shape(canvas, 23f, top + 36 + row * 15, 78f - row % 2 * 16, top + 40 + row * 15, 2f, LINE)
            }
        }
        finger(canvas, 50f, BAR + 8 - 84 * part(0.24f, 0.56f), 0.08f, 0.18f, 0.6f, 0.7f)
    }

    private fun drawTabs(canvas: Canvas) {
        val open = part(0.2f, 0.36f)
        val close = part(0.56f, 0.72f)
        // The cards lie over each other in a row; the front one goes up and the others follow it.
        for (index in 0 until 3) {
            val place = index - 2 + if (index < 2) close else 0f
            val scale = 1 - 0.36f * open
            val width = 100 * scale
            val left = (100 - width) / 2 + place * 32 * open
            val top = 26 * open - if (index == 2) close * 175 else 0f
            if (index < 2 && open == 0f) continue
            canvas.save()
            canvas.translate(x(left) - screen.left, y(top) - screen.top)
            canvas.scale(scale, scale, screen.left, screen.top)
            card(canvas, index = 2 - index, radius = 9 * open)
            canvas.restore()
        }
        bar(canvas, stackPress = pulse(0.13f, 0.24f))
        if (time < 0.4f) finger(canvas, 16f, BAR + 8, 0.03f, 0.12f, 0.2f, 0.28f)
        else finger(canvas, 52f, 108 - 70 * part(0.54f, 0.68f), 0.42f, 0.5f, 0.68f, 0.76f)
    }

    private fun drawBack(canvas: Canvas) {
        val pull = part(0.2f, 0.5f)
        val gone = part(0.56f, 0.74f)
        page(canvas, 0, -30 * (1 - gone))
        page(canvas, 1, pull * 12 + gone * 96)
        bar(canvas)
        val shown = pull * (1 - gone)
        if (shown > 0) {
            circle(canvas, -8 + 18 * shown, 96f, 8f, fill(Brand.INK))
            line.color = Brand.CREAM
            line.strokeWidth = 1.8f * unit
            val tip = -10 + 18 * shown
            canvas.drawLine(x(tip), y(96f), x(tip + 3.4f), y(92.6f), line)
            canvas.drawLine(x(tip), y(96f), x(tip + 3.4f), y(99.4f), line)
        }
        finger(canvas, 4 + 44 * pull, 104f, 0.06f, 0.16f, 0.54f, 0.64f)
    }

    // What the phone shows

    private fun page(canvas: Canvas, index: Int, left: Float) {
        canvas.save()
        canvas.translate(left * unit, 0f)
        card(canvas, index, radius = 0f)
        canvas.restore()
    }

    /** A page of its own color: a heading, a picture and some lines. */
    private fun card(canvas: Canvas, index: Int, radius: Float) {
        shape(canvas, 0f, 0f, 100f, 187f, radius, PAGES[index])
        val ink = INKS[index]
        shape(canvas, 10f, 22f, 62f, 30f, 3f, ink)
        shape(canvas, 10f, 38f, 90f, 86f, 6f, ink and 0xFFFFFF or 0x40000000)
        for (row in 0 until 4) shape(canvas, 10f, 96f + row * 11, if (row == 3) 56f else 90f, 100f + row * 11, 2f, ink and 0xFFFFFF or 0x2E000000)
    }

    private fun bar(canvas: Canvas, stackPress: Float = 0f) {
        shape(canvas, 0f, BAR - 6, 100f, 190f, 0f, 0xF2FFFFFF.toInt())
        shape(canvas, 37f, BAR, 63f, BAR + 16, 8f, LINE)
        line.color = Brand.INK
        line.strokeWidth = 1.6f * unit
        canvas.drawLine(x(46f), y(BAR + 8), x(54f), y(BAR + 8), line)
        canvas.drawLine(x(50f), y(BAR + 4), x(50f), y(BAR + 12), line)
        val grow = 1.5f * stackPress
        shape(canvas, 14f - grow, BAR + 1 - grow, 24f + grow, BAR + 13 + grow, 2.6f, INKS[1])
        shape(canvas, 10f - grow, BAR + 3 - grow, 20f + grow, BAR + 15 + grow, 2.6f, INKS[0])
        circle(canvas, 84f, BAR + 8, 7f, fill(LINE))
        canvas.drawLine(x(81f), y(BAR + 9.5f), x(84f), y(BAR + 6.5f), line)
        canvas.drawLine(x(84f), y(BAR + 6.5f), x(87f), y(BAR + 9.5f), line)
    }

    /** Comes down between the first two moments and lifts between the last two. */
    private fun finger(canvas: Canvas, x: Float, y: Float, comes: Float, down: Float, up: Float, gone: Float) {
        val share = part(comes, down) * (1 - part(up, gone))
        if (share <= 0) return
        val size = 9f + 4 * (1 - share)
        circle(canvas, x, y, size, fill(Brand.RED and 0xFFFFFF or ((0xCC * share).toInt() shl 24)))
        line.color = Brand.CREAM and 0xFFFFFF or ((0xFF * share).toInt() shl 24)
        line.strokeWidth = 1.6f * unit
        circle(canvas, x, y, size, line)
    }

    // Drawing in hundredths of the phone's width

    private fun x(value: Float) = screen.left + value * unit

    private fun y(value: Float) = screen.top + value * unit

    private fun shape(canvas: Canvas, left: Float, top: Float, right: Float, bottom: Float, radius: Float, color: Int) {
        rect.set(x(left), y(top), x(right), y(bottom))
        canvas.drawRoundRect(rect, radius * unit, radius * unit, fill(color))
    }

    private fun circle(canvas: Canvas, x: Float, y: Float, radius: Float, paint: Paint) =
        canvas.drawCircle(x(x), y(y), radius * unit, paint)

    private fun fill(color: Int) = fill.apply { this.color = color }

    /** How far a part of the move between two moments is, eased at both ends. */
    private fun part(from: Float, to: Float): Float {
        val share = ((time - from) / (to - from)).coerceIn(0f, 1f)
        return share * share * (3 - 2 * share)
    }

    private fun pulse(from: Float, to: Float) = sin(((time - from) / (to - from)).coerceIn(0f, 1f) * PI.toFloat())

    companion object {
        /** Of the phone, in its widths. */
        const val HEIGHT = 1.86f
        private const val BAR = 160f
        private const val LINE = 0x241B1D3A
        private val PAGES = intArrayOf(Brand.CREAM, 0xFFE4E8FF.toInt(), 0xFFFFE3DC.toInt())
        private val INKS = intArrayOf(Brand.BLUE, Brand.RED, 0xFFB4481F.toInt())
    }
}
