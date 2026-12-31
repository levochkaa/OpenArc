package com.levochkaa.openarc.ui.shell

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.PorterDuff
import android.graphics.PorterDuffXfermode
import android.graphics.Shader
import android.graphics.Typeface
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.sp
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * The site's name as the floating bar shows it. The panels that grow out of the bar draw it with this too, so it does not
 * change as one takes over from the other.
 */
internal class SiteName(private val context: Context) {
    val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { typeface = Typeface.create(Typeface.DEFAULT, 500, false) }
    private val fade = Paint().apply { xfermode = PorterDuffXfermode(PorterDuff.Mode.DST_IN) }
    private val fadeMatrix = Matrix()
    private val lock = Symbols.drawable(context, "lock.slash.fill", 12f, SymbolWeight.SEMIBOLD).mutate()

    init {
        fade.shader = LinearGradient(0f, 0f, context.dp(FADE), 0f, Color.TRANSPARENT, Color.BLACK, Shader.TileMode.CLAMP)
    }

    /** The site matters more than its size: a long one gives way down to four fifths. */
    fun barSize(text: String, room: Float): Float {
        paint.textSize = min(context.sp(17f), context.dp(24f))
        val width = paint.measureText(text)
        return if (width > room) paint.textSize * max(room / width, 0.8f) else paint.textSize
    }

    /** The name around [canvas]'s origin as in a bar's capsule this [wide], behind a lock where the site [isInsecure]. */
    fun drawOnBar(canvas: Canvas, text: String, isInsecure: Boolean, wide: Float, color: Int, alpha: Float) {
        val lockWidth = lockWidth(isInsecure)
        val room = barRoom(wide, isInsecure)
        paint.textSize = barSize(text, room)
        val length = min(paint.measureText(text), room)
        val start = -(length + lockWidth) / 2
        if (isInsecure) {
            val half = lock.intrinsicHeight / 2
            lock.setTint(color)
            lock.alpha = (alpha * 150).roundToInt()
            lock.setBounds(start.roundToInt(), -half, start.roundToInt() + lock.intrinsicWidth, half)
            lock.draw(canvas)
        }
        paint.color = color
        paint.alpha = (alpha * 255).roundToInt()
        draw(canvas, text, start + lockWidth, length, 0f)
    }

    /**
     * The name in [paint]'s size and color from [left] on, around the height [middle]. One longer than its [room] [keepsEnd],
     * which tells whose site it is, or else its start, and fades where it is cut.
     */
    fun draw(canvas: Canvas, text: String, left: Float, room: Float, middle: Float, keepsEnd: Boolean = true) {
        val baseline = middle - (paint.ascent() + paint.descent()) / 2
        val over = paint.measureText(text) - room
        if (over <= 0) return canvas.drawText(text, left, baseline, paint)
        val half = paint.textSize * 1.5f
        val layer = canvas.saveLayer(left, middle - half, left + room, middle + half, null)
        canvas.drawText(text, if (keepsEnd) left - over else left, baseline, paint)
        // It grows with what is cut, so a name on its way to a wider place does not lose it all at once.
        val length = min(over / context.dp(FADE / 2), 1f)
        fadeMatrix.setScale(if (keepsEnd) length else -length, 1f)
        fadeMatrix.postTranslate(if (keepsEnd) left else left + room, 0f)
        fade.shader.setLocalMatrix(fadeMatrix)
        canvas.drawRect(left, middle - half, left + room, middle + half, fade)
        canvas.restoreToCount(layer)
    }

    fun lockWidth(isInsecure: Boolean): Float = if (isInsecure) context.dp(18f) else 0f

    /** What a capsule this [wide] leaves the name between its buttons. */
    fun barRoom(wide: Float, isInsecure: Boolean): Float =
        max(wide - context.dp(SIDE_ROOM) * 2 - lockWidth(isInsecure), context.dp(20f))

    companion object {
        /** The buttons beside the name. */
        private const val SIDE_ROOM = 40f
        private const val FADE = 16f

        /** Its color on the bar, light at 0 and dark at 1. */
        fun color(darkness: Float): Int = mix(0xFF1C1C1E.toInt(), -1, darkness)
    }
}
