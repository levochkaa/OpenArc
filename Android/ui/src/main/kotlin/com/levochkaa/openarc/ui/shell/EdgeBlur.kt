package com.levochkaa.openarc.ui.shell

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.PorterDuff
import android.graphics.PorterDuffXfermode
import android.graphics.Shader
import android.view.View
import android.view.ViewGroup
import com.levochkaa.openarc.ui.kit.GlassBackdrop
import com.levochkaa.openarc.ui.kit.GlassStyle
import com.levochkaa.openarc.ui.kit.GlassView
import com.levochkaa.openarc.ui.kit.dp

/**
 * A blur of the page that grows from nothing to its full strength toward the window's bottom edge, under the floating
 * bar. Each of a few blurs is stronger than the last and starts lower.
 */
@SuppressLint("ViewConstructor")
internal class EdgeBlur(context: Context, backdrop: GlassBackdrop) : ViewGroup(context) {
    private class Step(val blur: Float, val from: Float, val to: Float)

    private val panes = STEPS.map { step ->
        GlassView(context).apply {
            style = GlassStyle(Color.TRANSPARENT, solid = Color.TRANSPARENT, blur = step.blur, saturation = 1f)
            this.backdrop = backdrop
        }
    }
    private val fades = STEPS.map { Paint().apply { xfermode = PorterDuffXfermode(PorterDuff.Mode.DST_IN) } }
    private val wash = Paint()

    /** 0 over a light page, 1 over a dark one. */
    var darkness = 0f
        set(value) {
            if (field == value) return
            field = value
            shade()
        }

    /** The bar above it is down by [collapse]. One that [vanishes] leaves nothing, so the blur's reach goes along. */
    fun follow(collapse: Float, vanishes: Boolean) {
        translationY = if (vanishes) collapse * dp(REACH) else 0f
    }

    init {
        setWillNotDraw(false)
        for (pane in panes) addView(pane)
    }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        setMeasuredDimension(MeasureSpec.getSize(widthSpec), MeasureSpec.getSize(heightSpec))
        for (pane in panes) pane.measure(widthSpec, heightSpec)
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        for (pane in panes) pane.layout(0, 0, right - left, bottom - top)
    }

    override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) {
        for ((step, fade) in STEPS.zip(fades)) {
            fade.shader = LinearGradient(
                0f, height * step.from, 0f, height * step.to, Color.TRANSPARENT, Color.BLACK, Shader.TileMode.CLAMP,
            )
        }
        shade()
    }

    private fun shade() {
        if (height == 0) return
        val color = mix(0x73FFFFFF, 0x59000000, darkness)
        wash.shader = LinearGradient(0f, height * 0.1f, 0f, height.toFloat(), color and 0xFFFFFF, color, Shader.TileMode.CLAMP)
        invalidate()
    }

    override fun drawChild(canvas: Canvas, child: View, drawingTime: Long): Boolean {
        val index = panes.indexOf(child)
        if (index < 0) return super.drawChild(canvas, child, drawingTime)
        val layer = canvas.saveLayer(0f, 0f, width.toFloat(), height.toFloat(), null)
        val more = super.drawChild(canvas, child, drawingTime)
        canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), fades[index])
        canvas.restoreToCount(layer)
        return more
    }

    override fun dispatchDraw(canvas: Canvas) {
        super.dispatchDraw(canvas)
        canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), wash)
    }

    companion object {
        /** How far above the bar it begins, in dp. */
        const val REACH = 28f

        private val STEPS = listOf(Step(3f, 0f, 0.35f), Step(8f, 0.2f, 0.65f), Step(18f, 0.5f, 1f))
    }
}
