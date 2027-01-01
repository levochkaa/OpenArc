package com.levochkaa.openarc.ui.switcher

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.BlurMaskFilter
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.text.TextPaint
import android.text.TextUtils
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.lerp
import com.levochkaa.openarc.ui.kit.sp
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** What a card says about its tab. */
data class TabEntry(
    val id: String, val title: String, val url: String, val isPrivate: Boolean, val isChat: Boolean, val isPinned: Boolean = false,
)

/** One tab in the switcher. It outlives layouts, so a card on its way keeps going when the tabs change. */
class TabCard(entry: TabEntry, val number: Int) {
    var entry = entry
        set(value) {
            field = value
            forgetTitle()
        }
    val id get() = entry.id

    /** Where it is drawn now. */
    val pose = Pose()

    /** Where its motion started; with [motion] it goes from there to its place, wherever that is by then. */
    val from = Pose()
    var motion: Glide? = null

    /** What it goes to when that is not its place among the others. */
    var to: Pose? = null

    /** Under the finger, in pixels, and how much larger it is drawn. */
    var dragX = 0f
    var dragY = 0f
    var lift = 1f

    /** Fades on its way out of the bar's stack, or into it, behind the two cards the stack shows. */
    var appear: Glide? = null
    var vanish: Glide? = null

    /** Drawn over the bar and not among the cards. */
    var isFlying = false

    /** The spring that takes it back after the finger lets go. */
    var falling: SpringValue? = null
    var lifting: Glide? = null

    /** The pin on its way in or out, and how much of it showed as that began. */
    var pinning: Glide? = null
    var pinFrom = 0f
    val pinShare: Float
        get() {
            val to = if (entry.isPinned) 1f else 0f
            return pinning?.let { lerp(pinFrom, to, it.share) } ?: to
        }

    /** Closed, and flying off. The others close the gap. */
    var isLeaving = false

    /** The page as it showed when the switcher opened, sharper than the kept picture. */
    var live: Bitmap? = null

    // The painter's: rebuilt only when the picture or the title's room changes.
    internal var shader: BitmapShader? = null
    internal var shaded: Bitmap? = null
    internal var titleWidth = -1f
    internal var shownTitle: CharSequence = ""
    internal var shownRoom = -1

    fun start(motion: Glide, to: Pose? = null) {
        from.set(pose)
        this.motion = motion
        this.to = to
    }

    internal fun forgetTitle() {
        titleWidth = -1f
        shownRoom = -1
    }
}

/** Draws cards. One per switcher; it allocates nothing while cards move, but for a title cut to a new length. */
class CardPainter(private val context: Context) {
    /** The page's own size and the parts of it the system's bars cover, which a card at rest leaves out. */
    var pageWidth = 0f
    var pageHeight = 0f
    var cropLeft = 0f
    var cropTop = 0f
    var cropRight = 0f
    var restingWidth = 0f
    var isRtl = false

    private val density = context.resources.displayMetrics.density
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val picture = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG or Paint.DITHER_FLAG)
    private val shadow = Paint(Paint.ANTI_ALIAS_FLAG).apply { maskFilter = BlurMaskFilter(7 * density, BlurMaskFilter.Blur.NORMAL) }
    private val ring = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 3 * density
        color = Color.WHITE
    }
    private val text = TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.WHITE
        typeface = Typeface.create(Typeface.DEFAULT, 500, false)
    }
    private val rect = RectF()
    private val iconShape = Path()
    private val matrix = Matrix()
    private val ellipsisStep = 4 * density
    private val eyes = glyph("eyes", 13f, SymbolWeight.MEDIUM, 0xBFFFFFFF.toInt())
    private val globe = glyph("globe", 40f, SymbolWeight.REGULAR, 0x993C3C43.toInt())
    private val cross = glyph("xmark", 12f, SymbolWeight.BOLD, Color.WHITE)
    private val pin = glyph("pin.fill", 12f, SymbolWeight.SEMIBOLD, Color.WHITE)
    private val chat = glyph("bubble.left.and.bubble.right.fill", 17f, SymbolWeight.REGULAR, Color.WHITE)
    private val largeChat = glyph("bubble.left.and.bubble.right.fill", 40f, SymbolWeight.REGULAR, 0x993C3C43.toInt())

    /** The title's line, and what it takes over the design's 20 points. */
    private var line = 20 * density
    val extraCaption: Float get() = line - 20 * density

    init {
        refreshFont()
    }

    fun refreshFont() {
        text.textSize = context.sp(12f)
        line = max(20 * density, text.fontMetrics.run { descent - ascent })
    }

    private fun glyph(name: String, size: Float, weight: SymbolWeight, color: Int): Drawable =
        Symbols.drawable(context, name, size, weight).mutate().apply { setTint(color) }

    /** The room a card takes, its title included. */
    fun bounds(pose: Pose, out: RectF) = out.set(
        pose.left, pose.top - (9 * density + line) * pose.scale, pose.right, pose.bottom,
    )

    /**
     * [bitmap] null and [isLoading]: its picture is on the way, so nothing white flashes meanwhile. [showsPage] false
     * draws only the title, for a card whose page flies elsewhere. [hidden] is [Pose.hiddenUnder] the next card.
     */
    fun draw(
        canvas: Canvas, card: TabCard, pose: Pose, bitmap: Bitmap?, icon: Bitmap?,
        isLoading: Boolean = false, showsPage: Boolean = true, isFocused: Boolean = false, hidden: Float = 0f,
    ) {
        if (pose.alpha <= 0f || pose.width <= 0f) return
        canvas.save()
        canvas.translate(pose.x, pose.y)
        if (pose.angle != 0f) canvas.rotate(pose.angle)
        if (showsPage) drawPage(canvas, card, pose, bitmap, icon, isLoading, isFocused, hidden)
        if (pose.caption > 0f) drawCaption(canvas, card, pose, icon)
        canvas.restore()
    }

    private fun drawPage(
        canvas: Canvas, card: TabCard, pose: Pose, bitmap: Bitmap?, icon: Bitmap?, isLoading: Boolean, isFocused: Boolean, hidden: Float,
    ) {
        val halfWidth = pose.width / 2
        val halfHeight = pose.height / 2
        if (pose.shadow > 0f) {
            shadow.color = alpha(0xFF000000.toInt(), 0.22f * pose.shadow * pose.alpha)
            rect.set(-halfWidth, -halfHeight + density, halfWidth, halfHeight + density)
            canvas.drawRoundRect(rect, pose.radius, pose.radius, shadow)
        }
        rect.set(-halfWidth + if (isRtl) hidden else 0f, -halfHeight, halfWidth - if (isRtl) 0f else hidden, halfHeight)
        if (bitmap != null) {
            picture.shader = shader(card, bitmap, pose)
            picture.alpha = (255 * pose.alpha).roundToInt()
            canvas.drawRoundRect(rect, pose.radius, pose.radius, picture)
        } else {
            fill.color = alpha(if (isLoading) 0xFF34333F.toInt() else Color.WHITE, pose.alpha)
            canvas.drawRoundRect(rect, pose.radius, pose.radius, fill)
            if (!isLoading) drawPlaceholder(canvas, card, pose, icon)
        }
        if (pose.dim > 0f) {
            fill.color = alpha(0xFF000000.toInt(), pose.dim * pose.alpha)
            canvas.drawRoundRect(rect, pose.radius, pose.radius, fill)
        }
        if (isFocused) canvas.drawRoundRect(rect, pose.radius, pose.radius, ring)
        if (pose.cross <= 0f) return
        drawBadge(canvas, pose, cross, 1, pose.cross * pose.alpha)
        val pinShare = card.pinShare.coerceIn(0f, 1f)
        if (pinShare > 0f) drawBadge(canvas, pose, pin, -1, pose.cross * pose.alpha * pinShare, lerp(0.3f, 1f, pinShare))
    }

    /**
     * The picture covers the card from the page's top. While the card fills the window the whole page shows; at rest the
     * parts under the system's bars are cut off, and a card taller than the page loses its sides evenly.
     * A picture taken before the screen turned shows the page's start instead: its middle may be bare.
     */
    private fun shader(card: TabCard, bitmap: Bitmap, pose: Pose): Shader {
        val shader = card.shader?.takeIf { card.shaded === bitmap }
            ?: BitmapShader(bitmap, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP).also {
                card.shader = it
                card.shaded = bitmap
            }
        val range = pageWidth - restingWidth
        val isTurned = bitmap.width > bitmap.height != pageWidth > pageHeight
        // The bars were elsewhere when it was taken: nothing is cut off.
        val cut = if (isTurned) 0f else if (range > 0) ((pageWidth - pose.width) / range).coerceIn(0f, 1f) else 1f
        val left = cropLeft * cut
        val top = cropTop * cut
        val visible = max(pageWidth - left - cropRight * cut, 1f)
        val height = max(pageWidth * bitmap.height / bitmap.width - top, 1f)
        val scale = max(pose.width / visible, pose.height / height)
        val pixels = scale * pageWidth / bitmap.width
        matrix.setScale(pixels, pixels)
        val start = if (isTurned) -pose.width / 2 else -visible * scale / 2
        matrix.postTranslate(start - left * scale, -pose.height / 2 - top * scale)
        shader.setLocalMatrix(matrix)
        return shader
    }

    private fun drawPlaceholder(canvas: Canvas, card: TabCard, pose: Pose, icon: Bitmap?) {
        val side = min(48 * density, pose.width / 3)
        val top = -pose.height / 2 + pose.height * 0.32f
        if (icon != null && !card.entry.isChat) {
            picture.shader = null
            picture.alpha = (255 * pose.alpha).roundToInt()
            rect.set(-side / 2, top, side / 2, top + side)
            canvas.drawBitmap(icon, null, rect, picture)
            rect.set(-pose.width / 2, -pose.height / 2, pose.width / 2, pose.height / 2)
        } else {
            drawGlyph(canvas, if (card.entry.isChat) largeChat else globe, 0f, top + side / 2, side, pose.alpha)
        }
    }

    /** The cross at the picture's trailing corner, [side] 1, or a pinned tab's pin at the leading one, -1. */
    private fun drawBadge(canvas: Canvas, pose: Pose, glyph: Drawable, side: Int, alpha: Float, size: Float = 1f) {
        val radius = 13.5f * density * pose.scale * size
        val middle = 20.5f * density * pose.scale
        val x = (pose.width / 2 - middle) * if (isRtl) -side else side
        val y = -pose.height / 2 + middle
        fill.color = alpha(0xFF000000.toInt(), 0.66f * alpha)
        canvas.drawCircle(x, y, radius, fill)
        drawGlyph(canvas, glyph, x, y, 14 * density * pose.scale * size, alpha)
    }

    private fun drawGlyph(canvas: Canvas, glyph: Drawable, x: Float, y: Float, side: Float, alpha: Float) {
        glyph.alpha = (255 * alpha).roundToInt()
        canvas.save()
        canvas.translate(x - side / 2, y - side / 2)
        // Whole bounds and a scale, so a glyph that grows does not step from pixel to pixel.
        canvas.scale(side / GLYPH, side / GLYPH)
        glyph.setBounds(0, 0, GLYPH, GLYPH)
        glyph.draw(canvas)
        canvas.restore()
    }

    private fun drawCaption(canvas: Canvas, card: TabCard, pose: Pose, icon: Bitmap?) {
        val entry = card.entry
        val alpha = pose.caption * pose.alpha
        val iconSide = 20 * density
        val pinAt = (if (entry.isPrivate) 50 else 26) * density
        // The grid's pin is on the picture. A card of the row shows its title's side only, so the pin goes there.
        val pinShare = if (entry.isPinned) 1 - pose.tile else 0f
        val titleAt = pinAt + 20 * density * pinShare
        if (card.titleWidth < 0) card.titleWidth = text.measureText(entry.title)
        val width = pose.width / pose.scale
        val centered = max(4 * density, (width - card.titleWidth - titleAt) / 2)
        val start = lerp(18 * density, centered, pose.tile)
        var room = width - start - titleAt - lerp(10f, 4f, pose.tile) * density
        // Short of the next card's icon.
        if (pose.titleRoom != Float.MAX_VALUE) room = min(room, pose.titleRoom - titleAt - 4 * density)

        canvas.save()
        canvas.translate(0f, -pose.height / 2)
        canvas.scale(pose.scale, pose.scale)
        canvas.translate(0f, -9 * density - line / 2)
        val iconX = side(start + iconSide / 2 - width / 2)
        rect.set(iconX - iconSide / 2, -iconSide / 2, iconX + iconSide / 2, iconSide / 2)
        when {
            entry.isChat -> drawGlyph(canvas, chat, iconX, 0f, iconSide, alpha)
            icon != null -> {
                picture.shader = null
                picture.alpha = (255 * alpha).roundToInt()
                iconShape.rewind()
                iconShape.addRoundRect(rect, 4 * density, 4 * density, Path.Direction.CW)
                canvas.save()
                canvas.clipPath(iconShape)
                canvas.drawBitmap(icon, null, rect, picture)
                canvas.restore()
            }
            else -> {
                fill.color = alpha(Color.WHITE, 0.15f * alpha)
                canvas.drawRoundRect(rect, 4 * density, 4 * density, fill)
            }
        }
        if (entry.isPrivate) drawGlyph(canvas, eyes, side(start + 36 * density - width / 2), 0f, 18 * density, alpha)
        if (pinShare > 0f) drawGlyph(canvas, pin, side(start + pinAt + 7 * density - width / 2), 0f, 15 * density, alpha * pinShare)
        if (pose.name > 0f && room > 8 * density) {
            val title = title(card, room)
            text.alpha = (255 * alpha * pose.name).roundToInt()
            text.textAlign = if (isRtl) Paint.Align.RIGHT else Paint.Align.LEFT
            val baseline = -(text.ascent() + text.descent()) / 2
            canvas.drawText(title, 0, title.length, side(start + titleAt - width / 2), baseline, text)
        }
        canvas.restore()
    }

    private fun side(x: Float) = if (isRtl) -x else x

    /** Cut to whole steps of room, so a scrolling title is not cut anew each frame. */
    private fun title(card: TabCard, room: Float): CharSequence {
        if (card.titleWidth <= room) return card.entry.title
        val steps = (room / ellipsisStep).toInt()
        if (steps != card.shownRoom) {
            card.shownRoom = steps
            card.shownTitle = TextUtils.ellipsize(card.entry.title, text, steps * ellipsisStep, TextUtils.TruncateAt.END)
        }
        return card.shownTitle
    }

    private fun alpha(color: Int, alpha: Float): Int =
        color and 0xFFFFFF or ((Color.alpha(color) * alpha.coerceIn(0f, 1f)).roundToInt() shl 24)

    private companion object {
        const val GLYPH = 48
    }
}
