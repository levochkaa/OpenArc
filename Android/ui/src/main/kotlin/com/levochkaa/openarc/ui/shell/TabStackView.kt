package com.levochkaa.openarc.ui.shell

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Shader
import android.view.View
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.lerp
import kotlin.math.min

/**
 * Two small tilted pictures of the tabs before this one. A card with no tab behind it stays blank and translucent, so
 * the stack always shows two; a blank front card cuts out the back one, as a picture would hide it.
 */
class TabStackView(context: Context) : View(context) {
    private class Card(val x: Float, val y: Float, val angle: Float) {
        var picture: Bitmap? = null
        var shader: BitmapShader? = null
        var isHidden = false
    }

    private val cards = arrayOf(Card(7.1f, -5.1f, 8.7f), Card(-7.3f, 3.8f, -19.4f))
    private val cardWidth = dp(CARD_WIDTH)
    private val cardHeight = dp(CARD_HEIGHT)
    private val radius = dp(CARD_RADIUS)
    private val rect = RectF(-cardWidth / 2, -cardHeight / 2, cardWidth / 2, cardHeight / 2)

    /** Smaller cards in the floating bar. */
    var cardScale = 1f
        set(value) {
            field = value
            invalidate()
        }
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val image = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private val edge = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = dp(0.5f)
    }
    private val outline = Path()
    private val matrix = Matrix()

    /** 0 to 1: how dark the bar is. */
    var darkness = 0f
        set(value) {
            field = value
            invalidate()
        }

    /** Shares of a picture's width to leave out: the strips of the status bar and of a cutout at the sides. */
    private var cropLeft = 0f
    private var cropTop = 0f
    private var cropRight = 0f

    /** 1 with the back card in its place, 0 with it under the front one. */
    private val fan = SpringValue(1f) { invalidate() }

    fun setCrop(left: Float, top: Float, right: Float) {
        if (left == cropLeft && top == cropTop && right == cropRight) return
        cropLeft = left
        cropTop = top
        cropRight = right
        cards.forEach(::fit)
        invalidate()
    }

    fun setPictures(front: Bitmap?, back: Bitmap?) {
        set(cards[0], front)
        set(cards[1], back)
        invalidate()
    }

    private fun set(card: Card, picture: Bitmap?) {
        if (card.picture === picture) return
        card.picture = picture
        card.shader = picture?.let { BitmapShader(it, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP) }
        fit(card)
    }

    /** Keeps the page's top in view; a page wider than the card fills its height and loses its sides evenly. */
    private fun fit(card: Card) {
        val picture = card.picture ?: return
        val area = StackPictureArea.of(picture.width.toFloat(), picture.height.toFloat(), cropLeft, cropTop, cropRight)
        val scale = cardWidth / area.width
        matrix.setTranslate(-area.left, -area.top)
        matrix.postScale(scale, scale)
        matrix.postTranslate(-cardWidth / 2, -cardHeight / 2)
        card.shader?.setLocalMatrix(matrix)
    }

    /** While flying cards stand in for these. */
    fun hide(front: Boolean, back: Boolean) {
        if (cards[0].isHidden == front && cards[1].isHidden == back) return
        cards[0].isHidden = front
        cards[1].isHidden = back
        invalidate()
    }

    /** The back card slides out from under the front one, as when a tab joins the stack behind the page. */
    fun fanOutBack() {
        fan.snapTo(0f)
        // At the spring's own pace the card closes the gap steadily, with no slow start.
        fan.animateTo(1f, Spring(0.285f), velocity = 22f, threshold = 0.002f)
    }

    /** The front (0) or back (1) card in this view's own space. */
    fun pose(slot: Int): StackPose {
        val card = cards[slot]
        return StackPose(
            width / 2f + dp(card.x) * cardScale, height / 2f + dp(card.y) * cardScale, cardWidth * cardScale, cardHeight * cardScale,
            card.angle, radius * cardScale,
        )
    }

    override fun onDraw(canvas: Canvas) {
        val (front, back) = cards
        canvas.scale(cardScale, cardScale, width / 2f, height / 2f)
        edge.color = if (darkness > 0.5f) 0x24FFFFFF else 0x24000000
        if (!back.isHidden) {
            canvas.save()
            val x = lerp(front.x, back.x, fan.value)
            val y = lerp(front.y, back.y, fan.value)
            if (front.picture == null && !front.isHidden) {
                outline.rewind()
                outline.addRoundRect(rect, radius, radius, Path.Direction.CW)
                matrix.setRotate(front.angle)
                matrix.postTranslate(width / 2f + dp(front.x), height / 2f + dp(front.y))
                outline.transform(matrix)
                canvas.clipOutPath(outline)
            }
            draw(canvas, back, x, y, lerp(front.angle, back.angle, fan.value))
            canvas.restore()
        }
        if (!front.isHidden) draw(canvas, front, front.x, front.y, front.angle)
    }

    private fun draw(canvas: Canvas, card: Card, x: Float, y: Float, angle: Float) {
        canvas.save()
        canvas.translate(width / 2f + dp(x), height / 2f + dp(y))
        canvas.rotate(angle)
        if (card.shader == null) {
            fill.color = mix(0x14000000, 0x1FFFFFFF, darkness)
            canvas.drawRoundRect(rect, radius, radius, fill)
        } else {
            image.shader = card.shader
            canvas.drawRoundRect(rect, radius, radius, image)
        }
        val inset = edge.strokeWidth / 2
        canvas.drawRoundRect(
            rect.left + inset, rect.top + inset, rect.right - inset, rect.bottom - inset, radius - inset, radius - inset, edge,
        )
        canvas.restore()
    }

    companion object {
        const val CARD_WIDTH = 25.8f
        const val CARD_HEIGHT = 29.3f
        const val CARD_RADIUS = 3.35f
    }
}

/** The part of a page's picture a card of the stack shows, in the picture's pixels. */
internal class StackPictureArea(val left: Float, val top: Float, val width: Float) {
    companion object {
        fun of(width: Float, height: Float, cropLeft: Float, cropTop: Float, cropRight: Float): StackPictureArea {
            val top = min(width * cropTop, height / 2)
            val free = width * (1 - cropLeft - cropRight).coerceAtLeast(0.1f)
            val shown = min(free, (height - top) * TabStackView.CARD_WIDTH / TabStackView.CARD_HEIGHT)
            return StackPictureArea(width * cropLeft + (free - shown) / 2, top, shown)
        }
    }
}
