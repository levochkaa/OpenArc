package com.levochkaa.openarc.ui.onboarding

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Shader
import android.view.View
import android.widget.FrameLayout
import com.levochkaa.openarc.ui.kit.dp
import kotlin.random.Random

/** The brand's colors, the same whatever the system's theme is. */
internal object Brand {
    const val BLUE = 0xFF3139FB.toInt()
    const val CREAM = 0xFFFFFADD.toInt()
    const val PAPER = 0xFFFFFCEC.toInt()
    const val INK = 0xFF1B1D3A.toInt()
    const val MUTED = 0xFF5B5B6B.toInt()
    const val RED = 0xFFE5262B.toInt()
    const val TILE = 0xFFF3EFD6.toInt()
}

/** The brand's blue with fine grain, as on the site: printed, not glowing. */
internal class BlueField(context: Context) : FrameLayout(context) {
    private val grain = Paint().apply {
        shader = BitmapShader(noise, Shader.TileMode.REPEAT, Shader.TileMode.REPEAT).apply {
            setLocalMatrix(Matrix().apply { setScale(dp(0.5f), dp(0.5f)) })
        }
    }

    init {
        setBackgroundColor(Brand.BLUE)
        setWillNotDraw(false)
    }

    override fun onDraw(canvas: Canvas) = canvas.drawPaint(grain)

    private companion object {
        const val SIDE = 128

        /** White at up to 7 percent. */
        val noise: Bitmap by lazy(LazyThreadSafetyMode.NONE) {
            Bitmap.createBitmap(
                IntArray(SIDE * SIDE) { (Random.nextInt(19) shl 24) or 0xFFFFFF }, SIDE, SIDE, Bitmap.Config.ARGB_8888,
            )
        }
    }
}

/** The arch of the app's icon, on the site's grid of 40 by 36. */
internal class ArchMark(context: Context) : View(context) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = Brand.CREAM }
    private val path = Path().apply {
        moveTo(20f, 3f)
        cubicTo(24f, 3f, 26f, 6f, 27.5f, 10f)
        lineTo(35f, 28f)
        cubicTo(36f, 30.5f, 34.5f, 33f, 32f, 33f)
        cubicTo(30f, 33f, 29f, 31.8f, 28f, 29.6f)
        lineTo(20f, 12f)
        lineTo(12f, 29.6f)
        cubicTo(11f, 31.8f, 10f, 33f, 8f, 33f)
        cubicTo(5.5f, 33f, 4f, 30.5f, 5f, 28f)
        lineTo(12.5f, 10f)
        cubicTo(14f, 6f, 16f, 3f, 20f, 3f)
        close()
    }

    override fun onDraw(canvas: Canvas) {
        canvas.scale(width / 40f, width / 40f)
        canvas.drawPath(path, paint)
    }
}
