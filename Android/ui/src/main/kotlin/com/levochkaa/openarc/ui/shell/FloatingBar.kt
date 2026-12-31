package com.levochkaa.openarc.ui.shell

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Outline
import android.graphics.Paint
import android.graphics.PorterDuff
import android.graphics.PorterDuffXfermode
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.view.View
import android.view.ViewOutlineProvider
import android.widget.FrameLayout
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.lerp
import com.levochkaa.openarc.ui.kit.sp
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * How the bottom bar stands: docked to the window's edge, or floating over the page as glass, with the site's address or
 * with the docked bar's three buttons alone.
 */
enum class BarStyle(val id: String) {
    DOCKED("docked"),
    FLOATING("floating"),
    BUTTONS("buttons");

    companion object {
        fun of(id: String): BarStyle = entries.firstOrNull { it.id == id } ?: DOCKED
    }
}

/** The piece of the floating bar a panel grows out of. */
enum class PanelSource { ADDRESS, NEW_TAB }

/** Where the floating bar's glass stands, in dp of the bar. */
internal class FloatingBarLayout(
    private val width: Float,
    private val height: Float,
    /** Room at the sides the bar keeps clear of. */
    private val left: Float = 0f,
    private val right: Float = 0f,
) {
    /** All the glass together. */
    val row: RectF
        get() {
            val from = max(MARGIN, left + 8)
            val to = width - max(MARGIN, right + 8)
            val length = min(to - from, MAX_WIDTH)
            val start = from + (to - from - length) / 2
            return RectF(start, TOP, start + length, TOP + SIDE)
        }

    val leading: RectF get() = row.apply { right = left + SIDE }
    val trailing: RectF get() = row.apply { left = right - SIDE }

    /** The capsule with the address, which narrows around New Tab in the middle as [share] goes to 1. */
    fun address(share: Float): RectF = row.apply {
        val half = CENTER_WIDTH / 2
        val middle = centerX()
        set(lerp(left + SIDE + GAP, middle - half, share), top, lerp(right - SIDE - GAP, middle + half, share), bottom)
    }

    /**
     * New Tab pulled by [share] over the place between the circles, and what is left of the address: out of its own
     * circle over the address, or, [centered], out of the middle to both sides.
     */
    fun pulled(share: Float, centered: Boolean): Pulled {
        if (share <= 0f) return Pulled(address(if (centered) 1f else 0f), trailing)
        if (centered) return Pulled(address(1f).toward(address(0f), share), trailing)
        val rest = address(0f)
        val plus = trailing.toward(RectF(rest.left, rest.top, trailing.right, rest.bottom), share)
        rest.right = max(plus.left - GAP, rest.left + SIDE / 2)
        return Pulled(rest, plus)
    }

    class Pulled(val address: RectF, val trailing: RectF)

    /** The small pill with the site's name that scrolling leaves; [drop] is how far down the bar has slid by then. */
    fun mini(titleWidth: Float, bottom: Float, drop: Float, vanishes: Boolean): RectF {
        val row = row
        val half = min(titleWidth + 28, row.width()) / 2
        val top = (if (vanishes) height + 20 else height - miniBottom(bottom) - MINI_HEIGHT) - drop
        return RectF(row.centerX() - half, top, row.centerX() + half, top + MINI_HEIGHT)
    }

    companion object {
        const val SIDE = 48f
        const val GAP = 8f
        const val TOP = 8f
        const val MARGIN = 28f
        const val MAX_WIDTH = 560f
        const val MINI_HEIGHT = 32f

        /** New Tab's capsule over the switcher. */
        const val CENTER_WIDTH = 96f

        fun height(bottom: Float, gestures: Float): Float =
            TOP + SIDE + if (BarView.hasButtons(bottom)) bottom + 8 else min(max(max(bottom - 6, 12f), gestures), 24f)

        /** Under the pill: the line of the way home, or the system's buttons. */
        fun miniBottom(bottom: Float): Float = if (BarView.hasButtons(bottom)) bottom + 6 else max(bottom - 6, 12f)

        fun collapsedHeight(bottom: Float): Float = miniBottom(bottom) + MINI_HEIGHT + 6
    }
}

internal fun RectF.toward(other: RectF, share: Float): RectF = RectF(
    lerp(left, other.left, share), lerp(top, other.top, share), lerp(right, other.right, share), lerp(bottom, other.bottom, share),
)

internal fun RectF.scaled(by: Float): RectF = RectF(left * by, top * by, right * by, bottom * by)

/** What stands on the address's glass: the site's name, and the page's load line, which the capsule cuts. */
@SuppressLint("ViewConstructor")
internal class AddressView(context: Context) : FrameLayout(context) {
    private val name = Paint(Paint.ANTI_ALIAS_FLAG).apply { typeface = Typeface.create(Typeface.DEFAULT, 500, false) }
    private val fade = Paint().apply { xfermode = PorterDuffXfermode(PorterDuff.Mode.DST_IN) }
    private val fadeMatrix = Matrix()
    private val lock = Symbols.drawable(context, "lock.slash.fill", 12f, SymbolWeight.SEMIBOLD).mutate()

    init {
        setWillNotDraw(false)
        fade.shader = LinearGradient(0f, 0f, dp(16f), 0f, Color.TRANSPARENT, Color.BLACK, Shader.TileMode.CLAMP)
        clipToOutline = true
        outlineProvider = object : ViewOutlineProvider() {
            override fun getOutline(view: View, outline: Outline) = outline.setRoundRect(0, 0, view.width, view.height, view.height / 2f)
        }
        asButton()
    }

    var title = ""
        set(value) {
            if (field == value) return
            // A swipe landed: the name that came in is the page's now, and the last one is on its way out.
            if (slide != 0f) {
                neighbor = field
                slide -= if (slide > 0) 1 else -1
            }
            field = value
            invalidate()
        }

    var isInsecure = false
        set(value) {
            if (field == value) return
            field = value
            invalidate()
        }

    var color = Color.BLACK
        set(value) {
            if (field == value) return
            field = value
            invalidate()
        }

    /** 0 in the open bar, 1 in the small pill. */
    var shrink = 0f
        set(value) {
            if (field == value) return
            field = value
            invalidate()
        }

    /** The name leaves for the switcher before its capsule narrows. */
    var nameAlpha = 1f
        set(value) {
            if (field == value) return
            field = value
            invalidate()
        }

    /** The capsule's width in the open bar: a name cut there does not reflow on the way to the pill. */
    var openWidth = 0f

    /** How far a swipe between tabs has taken the name, in widths of the capsule; the neighbor's follows it in. */
    var slide = 0f
        private set
    private var neighbor = ""

    fun setSlide(share: Float, neighbor: String?) {
        if (share == slide && (neighbor == null || neighbor == this.neighbor)) return
        slide = share.coerceIn(-1f, 1f)
        neighbor?.let { this.neighbor = it }
        invalidate()
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        val line = getChildAt(0) ?: return
        val y = (bottom - top - dp(1.5f)).roundToInt()
        val above = dp(LoadingLine.GLOW_ABOVE).roundToInt()
        line.measure(
            MeasureSpec.makeMeasureSpec(right - left, MeasureSpec.EXACTLY),
            MeasureSpec.makeMeasureSpec(dp(LoadingLine.GLOW_ABOVE + LoadingLine.GLOW_BELOW).roundToInt(), MeasureSpec.EXACTLY),
        )
        line.layout(0, y - above, right - left, y - above + line.measuredHeight)
    }

    private val lockWidth: Float get() = if (isInsecure) dp(18f) else 0f
    private val room: Float get() = max(openWidth - dp(SIDE_ROOM) * 2 - lockWidth, dp(20f))

    /** The name's width in the small pill, in pixels. */
    val shrunkWidth: Float
        get() {
            size(title, dp(240f))
            return (min(name.measureText(title), dp(240f)) + lockWidth) * SHRUNK
        }

    private fun size(text: String, room: Float) = fit(name, text, context, room)

    override fun onDraw(canvas: Canvas) {
        val away = width * 0.8f
        draw(canvas, title, slide * away, max(1 - abs(slide) * 1.8f, 0f), isInsecure)
        if (slide != 0f) draw(canvas, neighbor, (slide - if (slide < 0) -1 else 1) * away, max(abs(slide) * 1.8f - 0.8f, 0f), false)
    }

    private fun draw(canvas: Canvas, text: String, shift: Float, alpha: Float, isInsecure: Boolean) {
        val shown = alpha * nameAlpha
        if (shown <= 0f || text.isEmpty()) return
        val lockWidth = if (isInsecure) dp(18f) else 0f
        val room = room
        size(text, room)
        val whole = name.measureText(text)
        val length = min(whole, room)
        val scale = lerp(1f, SHRUNK, shrink)
        val saved = canvas.save()
        canvas.translate(width / 2f + shift, height / 2f)
        canvas.scale(scale, scale)
        val start = -(length + lockWidth) / 2
        if (isInsecure) {
            val half = lock.intrinsicHeight / 2
            lock.setTint(color)
            lock.alpha = (shown * 150).roundToInt()
            lock.setBounds(start.roundToInt(), -half, start.roundToInt() + lock.intrinsicWidth, half)
            lock.draw(canvas)
        }
        name.color = color
        name.alpha = (shown * 255).roundToInt()
        val baseline = -(name.ascent() + name.descent()) / 2
        val from = start + lockWidth
        if (whole <= room) {
            canvas.drawText(text, from, baseline, name)
        } else {
            // The end of a long name is what tells the site.
            val layer = canvas.saveLayer(from, -dp(24f), from + room, dp(24f), null)
            canvas.drawText(text, from + room - whole, baseline, name)
            fadeMatrix.setTranslate(from, 0f)
            fade.shader.setLocalMatrix(fadeMatrix)
            canvas.drawRect(from, -dp(24f), from + dp(16f), dp(24f), fade)
            canvas.restoreToCount(layer)
        }
        canvas.restoreToCount(saved)
    }

    companion object {
        /** The buttons beside the name. */
        const val SIDE_ROOM = 40f
        const val SHRUNK = 0.77f

        /** The site matters more than its size: a long one gives way down to four fifths. */
        fun fit(paint: Paint, text: String, context: Context, room: Float) {
            paint.textSize = min(context.sp(17f), context.dp(24f))
            val width = paint.measureText(text)
            if (width > room) paint.textSize *= max(room / width, 0.8f)
        }
    }
}
