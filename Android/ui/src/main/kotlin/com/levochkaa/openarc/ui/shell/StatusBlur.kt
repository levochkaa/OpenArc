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
import android.widget.FrameLayout
import com.levochkaa.openarc.ui.kit.GlassBackdrop
import com.levochkaa.openarc.ui.kit.GlassStyle
import com.levochkaa.openarc.ui.kit.GlassView
import com.levochkaa.openarc.ui.kit.frame

/**
 * The page under the clock, as iOS has it on an iPad, whose status bar is as low as Android's. A near blur keeps the shapes
 * of the page and weakens toward the lower edge, in steps that fade into each other. A wide one lies half over it.
 */
@SuppressLint("ViewConstructor")
internal class StatusBlur(context: Context, backdrop: GlassBackdrop) : FrameLayout(context) {
    /** It is whole down to [from] and gone at [to], in parts of the height. */
    private class Step(val blur: Float, val from: Float, val to: Float, val tint: Int = Color.TRANSPARENT, val alpha: Float = 1f)

    private val fades = STEPS.map { Paint().apply { xfermode = PorterDuffXfermode(PorterDuff.Mode.DST_IN) } }

    init {
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        for (step in STEPS) {
            val pane = GlassView(context).apply {
                style = GlassStyle(step.tint, solid = Color.TRANSPARENT, blur = step.blur, saturation = 1f)
                paneAlpha = step.alpha
                this.backdrop = backdrop
            }
            addView(pane, frame())
        }
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        for (index in 0 until childCount) getChildAt(index).layout(0, 0, right - left, bottom - top)
    }

    override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) {
        for ((step, fade) in STEPS.zip(fades)) {
            fade.shader = LinearGradient(
                0f, height * step.from, 0f, height * step.to, Color.BLACK, Color.TRANSPARENT, Shader.TileMode.CLAMP,
            )
        }
    }

    override fun drawChild(canvas: Canvas, child: View, drawingTime: Long): Boolean {
        val layer = canvas.saveLayer(0f, 0f, width.toFloat(), height.toFloat(), null)
        val more = super.drawChild(canvas, child, drawingTime)
        canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), fades[indexOfChild(child)])
        canvas.restoreToCount(layer)
        return more
    }

    private companion object {
        /**
         * Fitted to a hard edge under iOS's band: deviations of 1.4, 3.2 and 5.5 points near and 34 wide, and a tint under
         * which black turns to 11 of 255 and white to 254.
         */
        val STEPS = listOf(
            Step(2.1f, 0.72f, 0.9f), Step(5.2f, 0.5f, 0.72f), Step(9.2f, 0.3f, 0.5f),
            Step(58.5f, 0.35f, 0.9f, tint = 0x15EAEAEA, alpha = 0.57f),
        )
    }
}
