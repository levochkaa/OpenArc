package com.levochkaa.openarc.ui.kit

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ColorFilter
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PixelFormat
import android.graphics.drawable.Drawable
import android.text.TextPaint
import android.view.View
import androidx.core.graphics.ColorUtils
import androidx.core.graphics.PathParser
import kotlin.math.roundToInt

/** How heavy an outline glyph's stroke is, on the 24-unit grid. */
enum class SymbolWeight(val stroke: Float) { LIGHT(1.1f), REGULAR(1.45f), MEDIUM(1.7f), SEMIBOLD(1.95f), BOLD(2.2f) }

/**
 * The glyphs standing in for SF Symbols, by the symbol's name: the computers store a Space's icon as one, and the
 * desktop shell off the Mac draws the same glyphs (script/gpui_shell/symbols.py, Tabler Icons).
 */
object Symbols {
    private class Glyph(val isFilled: Boolean, val paths: List<Path>)

    private var glyphs: Map<String, Lazy<Glyph>>? = null
    private val pathData = Regex("""\bd="([^"]+)"""")

    /**
     * [name] is a symbol's name, or `emoji:🍏`. An unknown name takes the glyph of the symbol it extends, else a globe.
     * [color] is the one without a tint: an image view that is told to have none takes a drawable's own tint away.
     */
    fun drawable(context: Context, name: String, size: Float, weight: SymbolWeight = SymbolWeight.REGULAR, color: Int = Color.BLACK): Drawable =
        if (name.startsWith(EMOJI)) {
            EmojiDrawable(name.removePrefix(EMOJI), context.dp(size))
        } else {
            val glyph = glyph(context, name) ?: checkNotNull(glyph(context, "globe"))
            GlyphDrawable(glyph.paths, glyph.isFilled, context.dp(size * 1.2f), weight.stroke, color, mirrors = name == BACK)
        }

    fun exists(context: Context, name: String): Boolean = name.startsWith(EMOJI) || glyph(context, name) != null

    private fun glyph(context: Context, name: String): Glyph? {
        val all = glyphs ?: read(context).also { glyphs = it }
        // The table has only the glyph that always points left.
        var key = if (name == BACK) "chevron.left" else name
        while (key.isNotEmpty()) {
            all[key]?.let { return it.value }
            key = key.substringBeforeLast('.', "")
        }
        return null
    }

    private fun read(context: Context): Map<String, Lazy<Glyph>> =
        context.applicationContext.assets.open("symbols.txt").bufferedReader().useLines { lines ->
            lines.mapNotNull { line ->
                val fields = line.split('\t', limit = 4)
                if (fields.size < 4) return@mapNotNull null
                fields[0] to lazy(LazyThreadSafetyMode.NONE) {
                    val paths = pathData.findAll(fields[3]).map { PathParser.createPathFromPathData(it.groupValues[1]) }
                    Glyph(fields[1] == "f", paths.toList())
                }
            }.toMap()
        }

    const val EMOJI = "emoji:"
    private const val BACK = "chevron.backward"
}

private class GlyphDrawable(
    paths: List<Path>,
    isFilled: Boolean,
    private val side: Float,
    stroke: Float,
    private val color: Int,
    /** Turns around in a right-to-left view. */
    private val mirrors: Boolean,
) : Drawable() {
    private val path = Path().apply { paths.forEach(::addPath) }
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = if (isFilled) Paint.Style.FILL else Paint.Style.STROKE
        strokeWidth = stroke
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
        color = this@GlyphDrawable.color
    }
    private var tint: ColorStateList? = null
    private var opacity = 255

    override fun draw(canvas: Canvas) {
        canvas.save()
        canvas.translate(bounds.left.toFloat(), bounds.top.toFloat())
        canvas.scale(bounds.width() / GRID, bounds.height() / GRID)
        if (mirrors && layoutDirection == View.LAYOUT_DIRECTION_RTL) canvas.scale(-1f, 1f, GRID / 2, 0f)
        canvas.drawPath(path, paint)
        canvas.restore()
    }

    override fun onLayoutDirectionChanged(layoutDirection: Int) = mirrors

    override fun getIntrinsicWidth() = side.roundToInt()

    override fun getIntrinsicHeight() = side.roundToInt()

    override fun setTintList(tint: ColorStateList?) {
        this.tint = tint
        applyTint()
        invalidateSelf()
    }

    override fun isStateful() = tint?.isStateful == true

    override fun onStateChange(state: IntArray): Boolean = applyTint()

    private fun applyTint(): Boolean {
        val tinted = tint?.getColorForState(state, color) ?: color
        val color = ColorUtils.setAlphaComponent(tinted, Color.alpha(tinted) * opacity / 255)
        if (paint.color == color) return false
        paint.color = color
        return true
    }

    override fun setAlpha(alpha: Int) {
        opacity = alpha
        applyTint()
        invalidateSelf()
    }

    override fun setColorFilter(filter: ColorFilter?) {
        paint.colorFilter = filter
        invalidateSelf()
    }

    @Deprecated("Deprecated in Java")
    override fun getOpacity() = PixelFormat.TRANSLUCENT

    private companion object {
        const val GRID = 24f
    }
}

private class EmojiDrawable(private val emoji: String, private val side: Float) : Drawable() {
    private val paint = TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
        textSize = side
        textAlign = Paint.Align.CENTER
    }

    override fun draw(canvas: Canvas) {
        paint.textSize = side * bounds.height() / intrinsicHeight
        val metrics = paint.fontMetrics
        canvas.drawText(emoji, bounds.exactCenterX(), bounds.exactCenterY() - (metrics.ascent + metrics.descent) / 2, paint)
    }

    override fun getIntrinsicWidth() = (side * 1.2f).roundToInt()

    override fun getIntrinsicHeight() = (side * 1.2f).roundToInt()

    override fun setAlpha(alpha: Int) {
        paint.alpha = alpha
        invalidateSelf()
    }

    override fun setColorFilter(filter: ColorFilter?) {
        paint.colorFilter = filter
        invalidateSelf()
    }

    @Deprecated("Deprecated in Java")
    override fun getOpacity() = PixelFormat.TRANSLUCENT
}
