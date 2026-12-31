package com.levochkaa.openarc.ui.shell

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Outline
import android.graphics.RectF
import android.view.View
import android.view.ViewOutlineProvider
import android.widget.FrameLayout
import androidx.core.graphics.withSave
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.lerp
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * How the bottom bar stands: floating over the page as glass, its three buttons alone or with the site's address between
 * them, or docked to the window's edge.
 */
enum class BarStyle(val id: String) {
    FLOATING("floating"),
    ADDRESS("address"),
    DOCKED("docked");

    companion object {
        fun of(id: String): BarStyle = entries.firstOrNull { it.id == id } ?: FLOATING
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
    private val name = SiteName(context)

    init {
        setWillNotDraw(false)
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

    /** The name's width in the small pill, in pixels. */
    val shrunkWidth: Float
        get() {
            name.paint.textSize = name.barSize(title, dp(240f))
            return (min(name.paint.measureText(title), dp(240f)) + name.lockWidth(isInsecure)) * SHRUNK
        }

    override fun onDraw(canvas: Canvas) {
        val away = width * 0.8f
        draw(canvas, title, slide * away, max(1 - abs(slide) * 1.8f, 0f), isInsecure)
        if (slide != 0f) draw(canvas, neighbor, (slide - if (slide < 0) -1 else 1) * away, max(abs(slide) * 1.8f - 0.8f, 0f), false)
    }

    private fun draw(canvas: Canvas, text: String, shift: Float, alpha: Float, isInsecure: Boolean) {
        val shown = alpha * nameAlpha
        if (shown <= 0f || text.isEmpty()) return
        val scale = lerp(1f, SHRUNK, shrink)
        canvas.withSave {
            translate(width / 2f + shift, height / 2f)
            scale(scale, scale)
            name.drawOnBar(this, text, isInsecure, openWidth, color, shown)
        }
    }

    private companion object {
        const val SHRUNK = 0.77f
    }
}
