package com.levochkaa.openarc.ui.switcher

import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ColorFilter
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.PixelFormat
import android.graphics.RadialGradient
import android.graphics.Rect
import android.graphics.RenderNode
import android.graphics.Shader
import android.graphics.drawable.Drawable
import androidx.core.graphics.withTranslation

/** The app's own dark backdrop, behind the tab cards and where no page is open: deep blue with a warm glow at the right. */
class AppBackdrop : Drawable() {
    private val base = Paint(Paint.DITHER_FLAG)
    private val glow = Paint(Paint.DITHER_FLAG)

    /** Both gradients as one kept picture: painted anew with every frame of scrolling cards, they took most of its time. */
    private val layer = RenderNode("backdrop").apply { setUseCompositingLayer(true, null) }

    override fun onBoundsChange(bounds: Rect) {
        layer.discardDisplayList()
        val width = bounds.width().toFloat()
        val height = bounds.height().toFloat()
        if (width <= 0 || height <= 0) return
        base.shader = LinearGradient(0f, 0f, 0f, height, COLORS, STOPS, Shader.TileMode.CLAMP)
        glow.shader = RadialGradient(0f, 0f, 1f, GLOW, GLOW and 0xFFFFFF, Shader.TileMode.CLAMP).apply {
            setLocalMatrix(
                Matrix().apply {
                    setScale(width * 0.8f, height * 0.6f)
                    postTranslate(width, height * 0.54f)
                },
            )
        }
    }

    override fun draw(canvas: Canvas) {
        if (!canvas.isHardwareAccelerated || bounds.isEmpty) return paint(canvas)
        if (!layer.hasDisplayList()) {
            layer.setPosition(0, 0, bounds.width(), bounds.height())
            val recording = layer.beginRecording()
            recording.translate(-bounds.left.toFloat(), -bounds.top.toFloat())
            paint(recording)
            layer.endRecording()
        }
        canvas.withTranslation(bounds.left.toFloat(), bounds.top.toFloat()) { drawRenderNode(layer) }
    }

    private fun paint(canvas: Canvas) {
        canvas.drawRect(bounds, base)
        canvas.drawRect(bounds, glow)
    }

    override fun setAlpha(alpha: Int) {}

    override fun setColorFilter(filter: ColorFilter?) {}

    @Deprecated("Deprecated in Java")
    override fun getOpacity() = PixelFormat.OPAQUE

    private companion object {
        val COLORS = intArrayOf(
            Color.rgb(28, 27, 47), Color.rgb(29, 28, 47), Color.rgb(37, 35, 49),
            Color.rgb(41, 39, 50), Color.rgb(36, 36, 51), Color.rgb(34, 34, 51),
        )
        val STOPS = floatArrayOf(0f, 0.33f, 0.5f, 0.6f, 0.72f, 1f)
        val GLOW = Color.rgb(57, 33, 34)
    }
}
