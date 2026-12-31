package com.levochkaa.openarc.ui.tips

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.PorterDuff
import android.graphics.PorterDuffXfermode
import android.graphics.RadialGradient
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.text.SpannableString
import android.text.Spanned
import android.text.style.ImageSpan
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.TextView
import androidx.core.graphics.ColorUtils
import androidx.core.view.ViewCompat
import com.levochkaa.openarc.ui.kit.checkId
import com.levochkaa.openarc.ui.kit.window
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.Curves
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.alongRow
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.font
import com.levochkaa.openarc.ui.kit.isRtl
import com.levochkaa.openarc.ui.kit.padding
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.sp
import com.levochkaa.openarc.ui.kit.symbolButton
import com.levochkaa.openarc.ui.shell.EdgeBlur
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * A tip over the page: a dark card above the bar, its place in the row on a capsule, and a ring around the control it
 * is about. Only the card takes touches. The blue and pink glow is two views of its own, one under the bar and one over
 * the bar's material, so the bar does not dull it.
 */
@SuppressLint("ViewConstructor")
internal class TipView(context: Context, val tip: Tip, private val onClose: () -> Unit) : FrameLayout(context) {
    val glow = GlowView(context, isOverBar = false)
    val barGlow = GlowView(context, isOverBar = true)

    private val card = TipCard(context, tip) { onClose() }
    private val counter = TextView(context).apply {
        text = context.getString(R.string.oa_tip_arg_arg, "${tip.ordinal + 1}", "${Tip.entries.size}")
        font(11f, 500)
        typeface = Typeface.create(Typeface.MONOSPACE, 500, false)
        setTextColor(0x8CFFFFFF.toInt())
        gravity = Gravity.CENTER
        includeFontPadding = false
        minHeight = dp(22.5f).roundToInt()
        padding(dp(8.5f).roundToInt(), dp(3))
        background = rounded(0xFF0D0D0D.toInt(), dp(100f))
    }
    private val ring = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = dp(RING)
        color = Color.WHITE
    }
    private var target: Rect? = null
    private var controlsMiddle = 0
    private val barFrame = Rect()

    init {
        setWillNotDraw(false)
        checkId = "browser.tip"
        card.checkId = "browser.tip.card"
        addView(counter)
        addView(card)
        ViewCompat.setAccessibilityPaneTitle(card, context.getString(tip.title))
    }

    /** All in this view's space, which is the window's. */
    fun place(target: Rect?, controlsMiddle: Int, bar: Rect, isFloating: Boolean) {
        // Over the floating bar's blur, which begins above the bar and hides the glow under it by degrees.
        val above = if (isFloating) dp(EdgeBlur.REACH).roundToInt() else 0
        val height = bar.height() + above
        if (target == this.target && controlsMiddle == this.controlsMiddle && bar == barFrame && barGlow.width == bar.width() &&
            barGlow.height == height
        ) return
        this.target = target?.let(::Rect)
        this.controlsMiddle = controlsMiddle
        barFrame.set(bar)
        val x = target?.exactCenterX() ?: 0f
        val y = target?.exactCenterY() ?: controlsMiddle.toFloat()
        glow.aim(x, y, bar.width())
        barGlow.rise = above
        barGlow.aim(x - bar.left, y - bar.top + above, bar.width())
        // The bar lays out only what it knows.
        barGlow.layout(0, -above, bar.width(), bar.height())
        requestLayout()
        invalidate()
    }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val width = MeasureSpec.getSize(widthSpec)
        setMeasuredDimension(width, MeasureSpec.getSize(heightSpec))
        val across = min(context.window.edges.columnEnd(width) - (dp(INSET) * 2).roundToInt(), dp(400))
        card.measure(MeasureSpec.makeMeasureSpec(max(0, across), MeasureSpec.EXACTLY), MeasureSpec.UNSPECIFIED)
        counter.measure(MeasureSpec.UNSPECIFIED, MeasureSpec.UNSPECIFIED)
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        val x = (context.window.edges.columnEnd(width) - card.measuredWidth) / 2
        val y = controlsMiddle - dp(CARD_ABOVE_CONTROLS).roundToInt() - card.measuredHeight
        card.layout(x, y, x + card.measuredWidth, y + card.measuredHeight)
        val inset = dp(6.5f).roundToInt()
        val start = if (isRtl) x + card.measuredWidth - inset - counter.measuredWidth else x + inset
        val above = y - dp(10.5f).roundToInt() - counter.measuredHeight
        counter.layout(start, above, start + counter.measuredWidth, above + counter.measuredHeight)
    }

    private val outline = RectF()

    override fun onDraw(canvas: Canvas) {
        // Just outside the control's edge.
        outline.set(target ?: return)
        outline.inset(-dp(RING) / 2, -dp(RING) / 2)
        val radius = min(outline.width(), outline.height()) / 2
        canvas.drawRoundRect(outline, radius, radius, ring)
    }

    private val presence = SpringValue(0f) { show(it, rise = dp(12f) * (1 - it)) }

    private fun show(share: Float, rise: Float) {
        for (view in listOf(this, glow, barGlow)) view.alpha = share.coerceIn(0f, 1f)
        card.translationY = rise
        counter.translationY = rise
    }

    fun present() {
        presence.snapTo(0f)
        presence.animateTo(1f, Spring(0.35f), threshold = 0.001f)
    }

    fun dismiss() {
        presence.stop()
        val from = alpha
        val rise = card.translationY
        card.isEnabled = false
        animate(0.2f, Curves.easeOut, onEnd = {
            for (view in listOf(this, glow, barGlow)) (view.parent as? ViewGroup)?.removeView(view)
        }) { show(from * (1 - it), rise) }
    }

    private companion object {
        const val INSET = 20.5f
        const val RING = 3.5f

        /** The card's bottom above the controls' middle: clear of the bar and of the ring around a control. */
        const val CARD_ABOVE_CONTROLS = 40f
    }
}

/** The title, its line and the cross, set by their baselines as the design has them. */
@SuppressLint("ViewConstructor")
private class TipCard(context: Context, tip: Tip, onClose: () -> Unit) : ViewGroup(context) {
    private val title = label(22f, 700, Color.WHITE).apply {
        text = context.getString(tip.title)
        setLineSpacing(context.sp(23f) - paint.fontMetrics.run { descent - ascent }, 1f)
        ViewCompat.setAccessibilityHeading(this, true)
    }
    private val subtitle = label(13f, 400, 0x80FFFFFF.toInt()).apply { text = line(tip) }
    private val cross = context.symbolButton("xmark", 11f, context.getString(R.string.oa_close), SymbolWeight.SEMIBOLD, { 0x99FFFFFF.toInt() }) {
        onClose()
    }.apply { checkId = "browser.tip.close" }

    init {
        background = rounded(0xFF161617.toInt(), dp(20f))
        // The page under the card gets nothing.
        isClickable = true
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        for (view in listOf(title, subtitle, cross)) addView(view)
    }

    private fun label(size: Float, weight: Int, color: Int) = TextView(context).apply {
        font(size, weight)
        setTextColor(color)
        includeFontPadding = false
    }.alongRow()

    /** The control's glyph stands where the text has its argument. */
    private fun TextView.line(tip: Tip): CharSequence {
        val symbol = tip.symbol ?: return context.getString(tip.subtitle)
        val text = SpannableString(context.getString(tip.subtitle, GLYPH))
        val at = text.indexOf(GLYPH).takeIf { it >= 0 } ?: return text
        val icon = Symbols.drawable(context, symbol, textSize / resources.displayMetrics.density * 0.9f, SymbolWeight.MEDIUM).apply {
            setTint(currentTextColor)
            setBounds(0, 0, intrinsicWidth, intrinsicHeight)
        }
        text.setSpan(ImageSpan(icon, ImageSpan.ALIGN_CENTER), at, at + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        return text
    }

    private var titleTop = 0
    private var subtitleTop = 0

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val width = MeasureSpec.getSize(widthSpec)
        val inset = dp(INSET).roundToInt()
        title.measure(MeasureSpec.makeMeasureSpec(width - inset - dp(48), MeasureSpec.EXACTLY), MeasureSpec.UNSPECIFIED)
        subtitle.measure(MeasureSpec.makeMeasureSpec(width - inset * 2, MeasureSpec.EXACTLY), MeasureSpec.UNSPECIFIED)
        cross.measure(MeasureSpec.makeMeasureSpec(dp(48), MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(dp(48), MeasureSpec.EXACTLY))
        // Capitals are about 0.71 of the size of Android's font.
        titleTop = (dp(21f) - (title.baseline - title.textSize * 0.71f)).roundToInt()
        val lastBaseline = titleTop + title.layout.getLineBaseline(title.lineCount - 1)
        val step = max(dp(32f), subtitle.baseline + dp(12f))
        subtitleTop = (lastBaseline + step - subtitle.baseline).roundToInt()
        val end = subtitleTop + subtitle.layout.getLineBaseline(subtitle.lineCount - 1) + dp(21.5f)
        setMeasuredDimension(width, end.roundToInt())
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        val inset = dp(INSET).roundToInt()
        fun place(view: View, start: Int, y: Int) {
            val x = if (isRtl) width - start - view.measuredWidth else start
            view.layout(x, y, x + view.measuredWidth, y + view.measuredHeight)
        }
        place(title, inset, titleTop)
        place(subtitle, inset, subtitleTop)
        place(cross, width - dp(48), dp(2))
    }

    private companion object {
        const val INSET = 20.5f
        const val GLYPH = "\uFFFC"
    }
}

/** A pink glow just above the control and a fainter blue one beside it, toward the window's middle. */
@SuppressLint("ViewConstructor")
internal class GlowView(context: Context, private val isOverBar: Boolean) : View(context) {
    private class Blob(val color: Int, val alpha: Float, val x: Float, val y: Float, val across: Float, val down: Float)

    private val paints = BLOBS.map { blob ->
        Paint().apply {
            val color = { share: Float -> ColorUtils.setAlphaComponent(blob.color, (255 * blob.alpha * share).roundToInt()) }
            shader = RadialGradient(0f, 0f, 1f, intArrayOf(color(1f), color(0.6f), color(0f)), floatArrayOf(0f, 0.45f, 1f), Shader.TileMode.CLAMP)
        }
    }

    /** Over the bar it shows through most at the top edge and is gone a little further down. */
    private val fade = Paint().apply { xfermode = PorterDuffXfermode(PorterDuff.Mode.DST_IN) }

    /** How far above the bar it begins, coming in on the way to the bar's top. */
    var rise = -1
        set(value) {
            if (field == value) return
            field = value
            val length = value + dp(70f)
            fade.shader = LinearGradient(
                0f, 0f, 0f, length, intArrayOf(if (value > 0) 0 else OVER_BAR, OVER_BAR, 0), floatArrayOf(0f, value / length, 1f),
                Shader.TileMode.CLAMP,
            )
        }

    init {
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        if (isOverBar) setLayerType(LAYER_TYPE_HARDWARE, null)
    }

    private val matrix = Matrix()

    fun aim(x: Float, y: Float, width: Int) {
        val toward = if (x > width / 2f) -1 else 1
        BLOBS.forEachIndexed { index, blob ->
            matrix.setScale(dp(blob.across), dp(blob.down))
            matrix.postTranslate(x + dp(blob.x) * toward, y + dp(blob.y))
            paints[index].shader.setLocalMatrix(matrix)
        }
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        for (paint in paints) canvas.drawPaint(paint)
        if (isOverBar) canvas.drawPaint(fade)
    }

    private companion object {
        const val OVER_BAR = 0xD9000000.toInt()
        val BLOBS = listOf(
            Blob(0xFF5259D1.toInt(), 0.4f, 218f, -67f, 215f, 187f),
            Blob(0xFFD24DB8.toInt(), 0.672f, 31f, -53f, 202f, 116f),
        )
    }
}
