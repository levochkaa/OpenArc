package com.levochkaa.openarc.ui.spaces

import android.animation.Animator
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Shader
import android.view.View
import com.levochkaa.openarc.ui.kit.Curves
import com.levochkaa.openarc.ui.kit.Motion
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.lerp
import kotlin.math.roundToInt

/** A folder in two layers that swings open in perspective: flat while closed, tilted while its rows show. */
internal class FolderIcon(context: Context) : View(context) {
    /** A row reused for another folder takes its look without swinging. */
    private var folderId: String? = null
    private var isOpen = false
    private var share = 0f
    private var motion: Animator? = null

    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 1.5f
        color = STROKE
    }
    private val shade = Paint(Paint.ANTI_ALIAS_FLAG)
    private val plane = Matrix()
    private val values = FloatArray(9)

    init {
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    fun show(folderId: String, isOpen: Boolean) {
        val swings = folderId == this.folderId && isAttachedToWindow && Motion.isOn
        this.folderId = folderId
        if (isOpen == this.isOpen) return
        this.isOpen = isOpen
        motion?.cancel()
        val from = share
        val to = if (isOpen) 1f else 0f
        if (swings) {
            motion = animate(0.25f, SWING) { set(lerp(from, to, it)) }
        } else {
            set(to)
        }
    }

    private fun set(share: Float) {
        this.share = share
        invalidate()
    }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val side = dp(SIDE).roundToInt()
        setMeasuredDimension(side, side)
    }

    override fun onDraw(canvas: Canvas) {
        val scale = width / SIDE
        canvas.save()
        canvas.scale(scale, scale)
        // Both layers turn on the folder's lower left corner.
        canvas.translate(0f, SIDE)
        layer(canvas, BACK, backPath, BACK_FILL, backShade, lerp(0.2f, 1f, share))
        layer(canvas, FRONT, frontPath, Color.BLACK, frontShade, share)
        canvas.restore()
    }

    private fun layer(canvas: Canvas, tilt: FloatArray, path: Path, color: Int, gradient: Shader, shadeAlpha: Float) {
        for (index in values.indices) values[index] = lerp(FLAT[index], tilt[index], share)
        plane.setValues(values)
        canvas.save()
        canvas.concat(plane)
        fill.color = color
        canvas.drawPath(path, fill)
        shade.shader = gradient
        shade.alpha = (shadeAlpha * 255).toInt()
        canvas.drawPath(path, shade)
        canvas.drawPath(path, stroke)
        canvas.restore()
    }

    private companion object {
        const val SIDE = 17f
        const val STROKE = 0xFFF0F0F0.toInt()
        const val BACK_FILL = 0xFF969696.toInt()
        val SWING = Curves.cubic(0.25f, 0.1f, 0.25f, 1f)

        // Perspective transforms of the layers' plane, the same as the computers draw.
        val FLAT = floatArrayOf(1f, 0f, 0f, 0f, 1f, 0f, 0f, 0f, 1f)
        val BACK = floatArrayOf(0.848048f, 0.248782f, 3f, 0f, 0.882948f, 0f, 0.00151406f, -0.00113753f, 1f)
        val FRONT = floatArrayOf(0.848048f, -0.26496f, 3f, 0f, 0.866025f, 0f, 0.00151406f, 0.0012115f, 1f)

        val backPath = Path().apply {
            moveTo(2f, 0f)
            lineTo(7f, 0f)
            lineTo(10f, 2f)
            lineTo(15f, 2f)
            cubicTo(16.1046f, 2f, 17f, 2.89543f, 17f, 4f)
            lineTo(17f, 15f)
            cubicTo(17f, 16.1046f, 16.1046f, 17f, 15f, 17f)
            lineTo(2f, 17f)
            cubicTo(0.895431f, 17f, 0f, 16.1046f, 0f, 15f)
            lineTo(0f, 2f)
            cubicTo(0f, 0.895431f, 0.895431f, 0f, 2f, 0f)
            close()
            offset(0f, -SIDE)
        }
        val frontPath = Path().apply { addRoundRect(0f, -13f, SIDE, 0f, 2f, 2f, Path.Direction.CW) }
        val backShade = shade(0f, -SIDE, 0.6f * SIDE, 0f, 0.36f)
        val frontShade = shade(0.1f * SIDE, -13f, 0.9f * SIDE, 0f, 0.15f)

        fun shade(x0: Float, y0: Float, x1: Float, y1: Float, alpha: Float) =
            LinearGradient(x0, y0, x1, y1, Color.TRANSPARENT, Color.argb(alpha, 0f, 0f, 0f), Shader.TileMode.CLAMP)
    }
}
