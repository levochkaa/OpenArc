package com.levochkaa.openarc.ui.search

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.widget.FrameLayout
import androidx.core.graphics.withTranslation
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.lerp
import com.levochkaa.openarc.ui.shell.PlusSwap
import com.levochkaa.openarc.ui.shell.SiteName
import com.levochkaa.openarc.ui.shell.mix
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * The page menu's address row, for the search field that takes its place: its [frame] and the middle of its [name], in the
 * panel, and what the row shows of a name longer than its room.
 */
internal class RowOrigin(
    val frame: RectF, val name: String, val nameMiddle: Float, val nameSize: Float, val nameRoom: Float, val keepsEnd: Boolean,
    val fill: Int, val border: Int, val ink: Int,
)

/**
 * The bar's New Tab capsule widening into a panel's first row. It is laid out as the row, and only draws itself smaller
 * on the way, so what it holds does not reflow.
 */
@SuppressLint("ViewConstructor")
internal class BarCapsule(context: Context) : FrameLayout(context) {
    /** The row's own colors; the capsule's are the bar's. */
    var fill = 0
        set(value) {
            field = value
            invalidate()
        }
    var border = 0
        set(value) {
            field = value
            invalidate()
        }

    var isBarDark = true
        set(value) {
            field = value
            invalidate()
        }

    /** On the floating bar the closed capsule is the glass itself, with nothing of its own. */
    var isBare = false

    /** The address in place of the plus. */
    var title: String? = null
    var isInsecure = false

    /** What the bare capsule has in its place in the panel, before it widens. */
    var seatFill = 0

    /** The plus's and the title's color on the panel; null keeps the bar's. */
    var glyphOnPanel: Int? = null
    private var seat = 0f
    private var glass = 0f

    /** The page menu's row it starts as, in place of the bar's capsule. */
    var origin: RowOrigin? = null

    /** How far the title stands from the middle of the finished capsule: its place in the whole address. */
    var titleShift = 0f

    /**
     * How far the plus is from the middle of the bar's capsule: beside an address it stands at the end. As a finger lifts
     * the capsule it leaves with the address, and another comes in in the middle.
     */
    var plusShift = 0f

    /** Another panel draws the capsule now; what is on it still shows. */
    var isGone = false
        set(value) {
            field = value
            invalidate()
        }

    /** Where the capsule and its contents stand now, in this view. */
    val frame = RectF()
    private val capsule = RectF()

    /** How wide the capsule is in the bar. */
    val barWidth: Float get() = capsule.width()
    private var share = 1f
    private var plusAlpha = 0f
    private val plus = Symbols.drawable(context, "plus", 20f, SymbolWeight.SEMIBOLD).mutate()
    private val name = SiteName(context)
    private val path = Path()
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val line = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = max(1f, dp(0.33f))
    }

    init {
        setWillNotDraw(false)
        clipChildren = false
    }

    /** [frame] is in the parent. */
    fun setCapsule(frame: RectF, isBarDark: Boolean) {
        capsule.set(frame)
        this.isBarDark = isBarDark
        place()
    }

    fun moveCapsule(frame: RectF) {
        if (capsule == frame) return
        capsule.set(frame)
        place()
    }

    fun setLift(seat: Float, glass: Float) {
        this.seat = seat
        this.glass = glass
    }

    fun setShare(share: Float, plusAlpha: Float) {
        this.share = share
        this.plusAlpha = plusAlpha
        place()
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        super.onLayout(changed, left, top, right, bottom)
        place()
    }

    private fun place() {
        val row = origin?.frame
        if (share >= 1f || capsule.isEmpty && row == null) {
            frame.set(0f, 0f, width.toFloat(), height.toFloat())
        } else if (row != null) {
            frame.set(row.left - left, row.top - top, row.right - left, row.bottom - top)
            move(0f, 0f, width.toFloat(), height.toFloat(), share)
        } else {
            frame.set(capsule.left - left, capsule.top - top, capsule.right - left, capsule.bottom - top)
            if (seat > 0) {
                val side = height.toFloat()
                val half = min(frame.width(), width.toFloat()) / 2
                move(width / 2f - half, 0f, width / 2f + half, side, seat)
            }
            move(0f, 0f, width.toFloat(), height.toFloat(), share)
        }
        invalidate()
    }

    private fun move(left: Float, top: Float, right: Float, bottom: Float, share: Float) =
        frame.set(lerp(frame.left, left, share), lerp(frame.top, top, share), lerp(frame.right, right, share), lerp(frame.bottom, bottom, share))

    override fun dispatchDraw(canvas: Canvas) {
        val radius = frame.height() / 2
        val color = share.coerceIn(0f, 1f)
        val closedFill = origin?.fill ?: if (isBare) faded(seatFill, seat) else if (isBarDark) 0x1FFFFFFF else 0x1A000000
        val closedBorder = origin?.border ?: if (isBare) faded(border, seat) else if (isBarDark) 0x14FFFFFF else 0x1F000000
        paint.color = mix(closedFill, fill, color)
        line.color = mix(closedBorder, border, color)
        val inset = line.strokeWidth / 2
        if (!isGone) {
            canvas.drawRoundRect(frame, radius, radius, paint)
            canvas.drawRoundRect(
                frame.left + inset, frame.top + inset, frame.right - inset, frame.bottom - inset, radius - inset, radius - inset, line,
            )
        }
        if (plusAlpha > 0) drawGlyph(canvas)
        path.rewind()
        path.addRoundRect(frame, radius, radius, Path.Direction.CW)
        val before = canvas.save()
        canvas.clipPath(path)
        super.dispatchDraw(canvas)
        canvas.restoreToCount(before)
    }

    private fun drawGlyph(canvas: Canvas) {
        val barColor = if (title != null) SiteName.color(if (isBarDark) 1f else 0f) else if (isBarDark) -1 else 0xFF363636.toInt()
        // Quickly, while the glass is still light enough for the one and dark enough for the other.
        val tint = glyphOnPanel?.takeIf { isBare }?.let { mix(barColor, it, ((glass - 0.3f) / 0.15f).coerceIn(0f, 1f)) } ?: barColor
        origin?.let { return drawName(canvas, it) }
        title?.let { title ->
            // As in the bar, which shows its own again once the panel is gone.
            return canvas.withTranslation(frame.centerX(), frame.centerY()) {
                name.drawOnBar(this, title, isInsecure, capsule.width(), tint, plusAlpha)
            }
        }
        val half = plus.intrinsicWidth / 2
        val isBeside = plusShift != 0f && !PlusSwap.isInMiddle(seat)
        val shown = if (isBeside) PlusSwap.beside(seat) else if (plusShift != 0f) PlusSwap.middle(seat) else 1f
        val shift = if (isBeside) plusShift * frame.width() / max(capsule.width(), 1f) else 0f
        val x = (frame.centerX() + shift).roundToInt()
        val y = frame.centerY().roundToInt()
        plus.setBounds(x - half, y - half, x + half, y + half)
        plus.setTint(tint)
        plus.alpha = (plusAlpha * shown * 255).roundToInt()
        plus.draw(canvas)
    }

    /** The menu's name as its row has it, on the way to its place in the whole address. */
    private fun drawName(canvas: Canvas, row: RowOrigin) {
        name.paint.textSize = row.nameSize
        name.paint.color = mix(row.ink, glyphOnPanel ?: -1, share.coerceIn(0f, 1f))
        name.paint.alpha = (plusAlpha * 255).roundToInt()
        val length = name.paint.measureText(row.name)
        val room = min(length, row.nameRoom)
        val middle = frame.centerX() + lerp(row.nameMiddle - row.frame.centerX(), titleShift, share)
        val left = if (row.keepsEnd) middle + length / 2 - room else middle - length / 2
        name.draw(canvas, row.name, left, room, frame.centerY(), row.keepsEnd)
    }

    private fun faded(color: Int, share: Float) = mix(color and 0xFFFFFF, color, share.coerceIn(0f, 1f))
}
