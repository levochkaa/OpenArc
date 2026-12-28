package com.levochkaa.openarc.ui.search

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.widget.FrameLayout
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.lerp
import com.levochkaa.openarc.ui.shell.mix
import kotlin.math.max
import kotlin.math.roundToInt

/**
 * The bar's New Tab capsule widening into a panel's first row. It is laid out as the row, and only draws itself smaller
 * on the way, so what it holds does not reflow.
 */
@SuppressLint("ViewConstructor")
internal class BarCapsule(context: Context) : FrameLayout(context) {
    /** The row's own colors; the capsule's are the bar's. */
    var fill = 0
        set(value) {
            field = value
            invalidate()
        }
    var border = 0
        set(value) {
            field = value
            invalidate()
        }

    var isBarDark = true
        set(value) {
            field = value
            invalidate()
        }

    /** Where the capsule and its contents stand now, in this view. */
    val frame = RectF()
    private val capsule = RectF()
    private var share = 1f
    private var plusAlpha = 0f
    private val plus = Symbols.drawable(context, "plus", 20f, SymbolWeight.SEMIBOLD).mutate()
    private val path = Path()
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val line = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = max(1f, dp(0.33f))
    }

    init {
        setWillNotDraw(false)
        clipChildren = false
    }

    /** [frame] is in the parent. */
    fun setCapsule(frame: RectF, isBarDark: Boolean) {
        capsule.set(frame)
        this.isBarDark = isBarDark
        place()
    }

    fun setShare(share: Float, plusAlpha: Float) {
        this.share = share
        this.plusAlpha = plusAlpha
        place()
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        super.onLayout(changed, left, top, right, bottom)
        place()
    }

    private fun place() {
        if (share >= 1f || capsule.isEmpty) {
            frame.set(0f, 0f, width.toFloat(), height.toFloat())
        } else {
            frame.set(
                lerp(capsule.left - left, 0f, share), lerp(capsule.top - top, 0f, share),
                lerp(capsule.right - left, width.toFloat(), share), lerp(capsule.bottom - top, height.toFloat(), share),
            )
        }
        invalidate()
    }

    override fun dispatchDraw(canvas: Canvas) {
        val radius = frame.height() / 2
        val color = share.coerceIn(0f, 1f)
        paint.color = mix(if (isBarDark) 0x1FFFFFFF else 0x1A000000, fill, color)
        line.color = mix(if (isBarDark) 0x14FFFFFF else 0x1F000000, border, color)
        canvas.drawRoundRect(frame, radius, radius, paint)
        val inset = line.strokeWidth / 2
        canvas.drawRoundRect(
            frame.left + inset, frame.top + inset, frame.right - inset, frame.bottom - inset, radius - inset, radius - inset, line,
        )
        if (plusAlpha > 0) {
            val half = plus.intrinsicWidth / 2
            val x = frame.centerX().roundToInt()
            val y = frame.centerY().roundToInt()
            plus.setBounds(x - half, y - half, x + half, y + half)
            plus.setTint(if (isBarDark) -1 else 0xFF363636.toInt())
            plus.alpha = (plusAlpha * 255).roundToInt()
            plus.draw(canvas)
        }
        path.rewind()
        path.addRoundRect(frame, radius, radius, Path.Direction.CW)
        val before = canvas.save()
        canvas.clipPath(path)
        super.dispatchDraw(canvas)
        canvas.restoreToCount(before)
    }
}
