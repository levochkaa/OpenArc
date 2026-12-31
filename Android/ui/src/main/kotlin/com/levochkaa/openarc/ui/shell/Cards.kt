package com.levochkaa.openarc.ui.shell

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Shader
import android.view.View
import com.levochkaa.openarc.ui.kit.lerp
import kotlin.math.exp
import kotlin.math.max
import kotlin.math.min

/** How a page's picture stands on the screen as a card. Lengths are pixels, the angle degrees. Reused, never replaced. */
class CardPose {
    /** The part of the page the card shows. */
    var left = 0f
    var top = 0f
    var width = 0f
    var height = 0f

    /** The card's middle in the window. */
    var x = 0f
    var y = 0f
    var scale = 1f
    var angle = 0f

    /** Of the corners as they show, whatever the scale. */
    var radius = 0f
    var alpha = 1f

    fun content(left: Float, top: Float, width: Float, height: Float) = apply {
        this.left = left
        this.top = top
        this.width = width
        this.height = height
    }

    fun place(x: Float, y: Float, scale: Float, angle: Float = 0f, radius: Float, alpha: Float = 1f) = apply {
        this.x = x
        this.y = y
        this.scale = scale
        this.angle = angle
        this.radius = radius
        this.alpha = alpha
    }

    fun set(other: CardPose) = blend(other, other, 0f)

    fun blend(from: CardPose, to: CardPose, share: Float) = apply {
        left = lerp(from.left, to.left, share)
        top = lerp(from.top, to.top, share)
        width = lerp(from.width, to.width, share)
        height = lerp(from.height, to.height, share)
        x = lerp(from.x, to.x, share)
        y = lerp(from.y, to.y, share)
        scale = lerp(from.scale, to.scale, share)
        angle = lerp(from.angle, to.angle, share)
        radius = max(0f, lerp(from.radius, to.radius, share))
        alpha = lerp(from.alpha, to.alpha, share).coerceIn(0f, 1f)
    }
}

/** A page's picture on the page's own color, which shows where the picture has nothing. */
class PageCard(picture: Bitmap?, private val color: Int, private val pageWidth: Float) {
    val pose = CardPose()
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private var pageHeight = 0f

    var picture: Bitmap? = null
        set(value) {
            if (field === value || value == null) return
            field = value
            val scale = pageWidth / value.width
            pageHeight = value.height * scale
            paint.shader = BitmapShader(value, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP).apply {
                setLocalMatrix(Matrix().apply { setScale(scale, scale) })
            }
        }

    init {
        this.picture = picture
    }

    internal fun draw(canvas: Canvas) {
        val pose = pose
        if (pose.alpha <= 0f || pose.scale <= 0f) return
        canvas.save()
        canvas.translate(pose.x, pose.y)
        canvas.rotate(pose.angle)
        canvas.scale(pose.scale, pose.scale)
        canvas.translate(-pose.left - pose.width / 2, -pose.top - pose.height / 2)
        val radius = pose.radius / pose.scale
        val right = pose.left + pose.width
        val bottom = pose.top + pose.height
        val alpha = (pose.alpha * 255).toInt()
        val isCovered = paint.shader != null && pageHeight >= bottom - 1
        if (!isCovered) {
            fill.color = color
            fill.alpha = alpha
            canvas.drawRoundRect(pose.left, pose.top, right, bottom, radius, radius, fill)
        }
        if (paint.shader != null) {
            paint.alpha = alpha
            if (!isCovered) canvas.clipRect(pose.left, pose.top, right, pageHeight)
            canvas.drawRoundRect(pose.left, pose.top, right, bottom, radius, radius, paint)
        }
        canvas.restore()
    }
}

/** Draws pages as cards while they move: one is a texture and a matrix, so nothing lays out or allocates in a frame. */
class CardLayer(context: Context) : View(context) {
    private val cards = ArrayList<PageCard>(2)

    init {
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        visibility = GONE
    }

    fun show(card: PageCard) {
        remove(card)
        cards += card
        visibility = VISIBLE
        invalidate()
    }

    fun remove(card: PageCard) {
        cards.remove(card)
        if (cards.isEmpty()) visibility = GONE
        invalidate()
    }

    fun clear() {
        cards.clear()
        visibility = GONE
    }

    override fun onDraw(canvas: Canvas) {
        for (index in 0 until cards.size) cards[index].draw(canvas)
    }
}

/** Where the cards of a swipe along the bar go. Lengths are pixels; [dp] is one point's. */
internal class SwipeGeometry(
    val width: Float, val height: Float, private val safeTop: Float, val barTop: Float, private val dp: Float,
    private val stackFront: StackPose, private val stackBack: StackPose,
) {
    private val rowHeight = height - safeTop

    /** The page between the status bar and the bar's edge, a little smaller than the screen. */
    val rowScale = (barTop - ROW_BOTTOM_GAP * dp - ROW_TOP * dp).coerceAtLeast(dp) / rowHeight.coerceAtLeast(1f)
    private val rowY = (ROW_TOP * dp + barTop - ROW_BOTTOM_GAP * dp) / 2

    fun full(into: CardPose, shiftX: Float = 0f, rounding: Float = 0f) = into.content(0f, 0f, width, height)
        .place(width / 2 + shiftX, height / 2, 1f, radius = RADIUS * dp * rounding.coerceIn(0f, 1f))

    /**
     * The row carried [travel] along: the page's card keeps its near side where the page's was, and the other tab's is
     * beside it. [direction] is 1 toward the previous tab, which comes from the left.
     */
    fun row(outgoing: CardPose, incoming: CardPose, travel: Float, direction: Int, trail: Float = 0f) {
        val x = width / 2 + travel - direction * ((width - width * rowScale) / 2 + trail * dp)
        rowCard(outgoing, x)
        rowCard(incoming, x - direction * (width * rowScale + ROW_GAP * dp))
    }

    private fun rowCard(into: CardPose, x: Float) =
        into.content(0f, safeTop, width, rowHeight).place(x, rowY, rowScale, radius = RADIUS * dp)

    /** Where the other tab's card waits before the row shows it: in the stack, or past the right side. */
    fun source(into: CardPose, direction: Int) {
        if (direction > 0) {
            into.content(0f, safeTop, width, rowHeight)
                .place(stackFront.x, stackFront.y, stackFront.width / width, stackFront.angle, stackFront.radius, alpha = 0f)
        } else {
            rowCard(into, width + width * rowScale / 2 + ROW_GAP * dp)
        }
    }

    /** Past the right side, where the row carries a page left for the one before it. */
    fun gone(into: CardPose) = rowCard(into, width / 2 + width * rowScale + ROW_GAP * dp)

    /** One of the stack's cards; it shows the page's top in its own shape. */
    fun stack(into: CardPose, isBack: Boolean, alpha: Float = 1f) {
        val card = if (isBack) stackBack else stackFront
        stackContent(into)
        into.place(card.x, card.y, card.width / into.width.coerceAtLeast(1f), card.angle, card.radius, alpha)
    }

    private fun stackContent(into: CardPose) {
        val tall = min(width * stackFront.height / stackFront.width, rowHeight)
        val wide = tall * stackFront.width / stackFront.height
        into.content((width - wide) / 2, safeTop, wide, tall)
    }

    /** The page pulled [progress] of the way up: it shrinks into a card that rests on the bar. */
    fun lifted(into: CardPose, progress: Float) {
        val share = max(progress, 0f)
        val early = min(1f, share * 2)
        val scale = 1 - 0.29f * share
        val top = safeTop * early
        val bottom = height - (height - barTop + LIFT_BOTTOM_GAP * dp) * early
        into.content(0f, top, width, height - top).place(
            LIFT_LEFT * dp * early + width * scale / 2, bottom - (height - top) * scale / 2, scale,
            radius = RADIUS * dp * min(share * 4, 1f),
        )
    }

    /** The stack's front card on its way up, held by the finger near its upper right. */
    fun pulled(into: CardPose, progress: Float, fingerX: Float, fingerY: Float, startX: Float, startY: Float) {
        val share = progress.coerceIn(0f, 1f)
        stackContent(into)
        val stackScale = stackFront.width / into.width.coerceAtLeast(1f)
        val scale = lerp(stackScale, PULL_SCALE, share)
        // A stack card shows the top of the page; the pulled one grows to all of it.
        val opened = min(1f, share * 1.5f)
        into.content(
            lerp(into.left, 0f, opened), safeTop, lerp(into.width, width, opened), lerp(into.height, rowHeight, opened),
        )
        val x = fingerX + (0.5f - PULL_GRIP_X) * into.width * scale + (stackFront.x - startX) * (1 - share)
        val y = fingerY + (0.5f - PULL_GRIP_Y) * into.height * scale + (stackFront.y - startY) * (1 - share)
        into.place(
            if (share == 0f) stackFront.x else x, if (share == 0f) stackFront.y else y, scale,
            stackFront.angle * (1 - share), stackFront.radius + 12 * dp * share,
        )
    }

    companion object {
        const val RADIUS = 34f
        private const val ROW_TOP = 62f
        private const val ROW_BOTTOM_GAP = 20f
        private const val ROW_GAP = 30f
        private const val LIFT_LEFT = 24f
        private const val LIFT_BOTTOM_GAP = 23f
        private const val PULL_SCALE = 0.4f
        private const val PULL_GRIP_X = 0.65f
        private const val PULL_GRIP_Y = 0.28f
    }
}

/** A number that trails a moving target on a critically damped spring, one step a frame. */
internal class Follower(private val stiffness: Float) {
    var position = 0f
    private var velocity = 0f

    fun step(target: Float, time: Float) {
        val offset = position - target
        val decay = exp(-stiffness * time)
        val lead = velocity + stiffness * offset
        position = target + (offset + lead * time) * decay
        velocity = (velocity - stiffness * lead * time) * decay
    }
}

internal object SwipeRules {
    /** Where a sideways swipe turns the page into a card of the row, in dp. */
    const val ROW_THRESHOLD = 52f

    /** The same for the system's Back, whose finger the page follows only a little before that. */
    const val BACK_THRESHOLD = 76f
    const val BACK_RESISTANCE = 0.11f
    const val BACK_TRAIL = 10f

    /** How far up a swipe goes to pull the previous tab out all the way. */
    const val UP_TRAVEL = 380f

    /** Lets go [along] toward the other tab at [velocity] that way; dp and dp a second. */
    fun landsSideways(along: Float, velocity: Float, width: Float): Boolean =
        along > 0 && (along > width * 0.3f || velocity > 400)

    /** Any real lift lands unless the finger heads back down. */
    fun landsUp(lift: Float, downwardVelocity: Float): Boolean = lift > 40 && downwardVelocity < 300

    /** A short lift still moving up opens search; a held one needs 50 dp. */
    fun liftOpensSearch(travel: Float, velocity: Float): Boolean =
        velocity < -400 || travel > 12 && velocity < -100 || travel > 50 && velocity < 100

    /** A page dragged up goes on to the tabs, unless it was hardly moved or heads back down. */
    fun dragOpensTabs(travel: Float, velocity: Float): Boolean = velocity < -400 && travel > 8 || travel > 60 && velocity < 250

    /** New Tab pulled far enough out, or flicked, opens search. */
    fun pullOpensSearch(travel: Float, width: Float, velocity: Float): Boolean =
        travel > 0 && velocity > -100 && (travel > pullReach(width) || velocity > 400)

    /** How far a slow pull takes New Tab until letting go opens search. */
    fun pullReach(width: Float): Float = min(width * 0.3f, 160f)
}
