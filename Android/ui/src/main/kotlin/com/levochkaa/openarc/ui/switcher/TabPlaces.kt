package com.levochkaa.openarc.ui.switcher

import android.graphics.Rect
import androidx.core.graphics.Insets
import com.levochkaa.openarc.ui.kit.lerp
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.exp
import kotlin.math.floor
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sqrt

/** Where a card is and how it looks, in pixels. Reused from frame to frame. */
class Pose {
    /** The card's middle. */
    var x = 0f
    var y = 0f
    var width = 0f
    var height = 0f
    var radius = 0f

    /** Degrees. */
    var angle = 0f

    /** How much smaller its title and shadow are drawn, on the way to the bar's tab stack. */
    var scale = 1f
    var alpha = 1f

    /** The site's icon and the title above the card; [name] is the title alone. */
    var caption = 1f
    var name = 1f

    /** How much darker it is than the card in the middle. */
    var dim = 0f
    var shadow = 1f

    /** 0: a card of the row, 1: a tile of the grid, with its title centered and a cross. */
    var tile = 0f
    var cross = 0f

    /** From this card's leading edge to the next one over it. */
    var titleRoom = Float.MAX_VALUE

    val left get() = x - width / 2
    val top get() = y - height / 2
    val right get() = x + width / 2
    val bottom get() = y + height / 2

    fun set(other: Pose) = mix(other, other, 1f)

    /** [share] of the way between two poses; a bouncing spring goes past 1. */
    fun mix(from: Pose, to: Pose, share: Float) {
        titleRoom = to.titleRoom
        x = lerp(from.x, to.x, share)
        y = lerp(from.y, to.y, share)
        width = max(0f, lerp(from.width, to.width, share))
        height = max(0f, lerp(from.height, to.height, share))
        radius = max(0f, lerp(from.radius, to.radius, share))
        angle = lerp(from.angle, to.angle, share)
        scale = lerp(from.scale, to.scale, share)
        val part = share.coerceIn(0f, 1f)
        alpha = lerp(from.alpha, to.alpha, part)
        caption = lerp(from.caption, to.caption, part)
        name = lerp(from.name, to.name, part)
        dim = lerp(from.dim, to.dim, part)
        shadow = lerp(from.shadow, to.shadow, part)
        tile = lerp(from.tile, to.tile, part)
        cross = lerp(from.cross, to.cross, part)
    }

    /**
     * How much of its picture's trailing side need not be drawn under [front], the card that lies over it. Its corners
     * are round, so the picture ends as much under it as its own corners take.
     */
    fun hiddenUnder(front: Pose, isRtl: Boolean): Float {
        if (front.alpha < 1f || angle != 0f || front.angle != 0f || front.top > top || front.bottom < bottom) return 0f
        val reach = front.radius + radius
        val hidden = when {
            isRtl -> if (front.left > left) 0f else front.right - reach - left
            else -> if (front.right < right) 0f else right - front.left - reach
        }
        return hidden.coerceIn(0f, max(0f, width - 2 * radius))
    }

    fun contains(px: Float, py: Float) = px in left..right && py in top..bottom

    /** How far this card has to move toward the row's end to lie beside [other] and not over or under it. */
    fun clearanceFrom(other: Pose, gap: Float, isRtl: Boolean): Float =
        max(0f, if (isRtl) right + gap - other.left else other.right + gap - left)
}

/** The row of overlapping cards, the newest at the end and on top. Lengths are pixels, shares are of the window's width. */
class TabRow(private val width: Float, private val height: Float, topInset: Float, private val count: Int, density: Float) {
    private val radius = RADIUS * density

    /** A card is the page below the status bar, as wide as that is for its height. */
    val cardHeight = (height * 0.65f).roundToInt().toFloat()
    val cardWidth = cardHeight * width / max(height - topInset, 1f)

    /** The finger's travel that moves the row one card. */
    val step = max(width * 0.345f, 1f)

    /** How far up a card in the middle goes until it is off the top. */
    val wayOff = height / 2 + height * 0.0157f + cardHeight / 2

    /** [recession] is how many steps further back an older card goes behind one pulled down, or forward, below zero. */
    fun place(index: Int, position: Float, pose: Pose, recession: Float = 0f) {
        val offset = index - position
        // Older cards recede a little into the stack: their leading edges keep their places in the row.
        val back = (-offset + min(recession, 0f)).coerceIn(0f, 2f) + max(recession, 0f)
        val shrink = 1 - 0.0065f * back - 0.0125f * back * back
        val left = left(index, position, recession)
        pose.width = cardWidth * shrink
        pose.height = cardHeight * shrink
        pose.x = left + pose.width / 2
        pose.y = height / 2 + height * 0.0157f
        pose.radius = radius
        pose.angle = 0f
        pose.scale = 1f
        pose.alpha = 1f
        pose.caption = ((if (offset < 0) 1 + 0.32f * offset else min(1f, 2 - offset)) - 0.32f * recession).coerceIn(0f, 1f)
        pose.name = max(0f, 1 - abs(offset) * 1.4f)
        pose.dim = 0.17f * back
        pose.shadow = 1f
        pose.tile = 0f
        pose.cross = 0f
        pose.titleRoom = if (index + 1 < count) left(index + 1, position) - left else Float.MAX_VALUE
    }

    private fun left(index: Int, position: Float, recession: Float = 0f): Float {
        val offset = index - position
        val last = max(count - 1, 0).toFloat()
        // At either end of the row the card in front sits in the middle; between them it moves over to show an older one.
        val between = position.coerceIn(0f, 1f) * (last - position).coerceIn(0f, 1f)
        val centered = (width - cardWidth) / 2
        val focused = centered + (width * 0.211f - centered) * between
        // Older cards bunch up toward the edge, closer still at the row's end. A card in the middle goes on along the same
        // curve when a newer one on its way up draws it forward.
        val spread = width * 0.18f * (0.76f + 0.24f * between) / (1 - exp(-BUNCH))
        val left = focused - spread * (1 - exp(BUNCH * (min(offset, 0f) - recession)))
        if (offset <= 0) return left
        // The newest card leaves more of the one before it in view.
        val extra = if (index == count - 1) min(offset, 1f) * between * width * 0.062f else 0f
        return left + offset * width * 0.495f + extra
    }

    /**
     * How many steps the older cards go back behind a card pulled [offset] down, or forward, below zero, behind one on its
     * way up: a whole step, to close the gap, by the time it is off the top.
     */
    fun recession(offset: Float): Float = max(-1f, offset / wayOff)

    /** Whether the cards over this one hide it. */
    fun isBuried(index: Int, position: Float): Boolean = index - position < -OLDER

    /** Whether the row at rest shows this card, or nearly. */
    fun isNear(index: Int, position: Float): Boolean = index - position in -OLDER.toFloat()..NEWER.toFloat()

    companion object {
        private const val OLDER = 6
        private const val NEWER = 2

        /** The most cards that are near at once. */
        const val NEAR = OLDER + 1 + NEWER
        const val RADIUS = 26f
        private const val BUNCH = 1.16f

        /** How long a flick's speed carries the row on, in seconds. */
        const val FLICK_REACH = 0.14f

        /** How far down a card goes, in dp: easily at first, even ahead of the finger, and harder and harder further. */
        fun pulled(travel: Float): Float = 10 * sqrt(travel)

        /** The card the row settles on after a flick at [speed], in cards per second; one card at least. */
        fun landing(position: Float, speed: Float, isFlick: Boolean): Int {
            val landing = (position + speed * FLICK_REACH).roundToInt()
            return when {
                !isFlick -> landing
                speed > 0 -> max(landing, ceil(position).toInt())
                else -> min(landing, floor(position).toInt())
            }
        }
    }
}

/** What the cards keep clear of. A window large both ways gives them its whole width: a camera at its side covers little there. */
fun switcherInsets(bars: Insets, width: Int, height: Int, density: Float): Insets =
    if (min(width, height) >= 600 * density) Insets.of(0, bars.top, 0, bars.bottom) else bars

/** The grid. The same frames serve drawing, touches and the way to and from the page. Lengths are pixels. */
class TabGrid(
    private val width: Float,
    private val height: Float,
    insets: Insets,
    private val count: Int,
    private val density: Float,
    isFoldable: Boolean,
    /** What a large font adds to the title's height. */
    extraCaption: Float = 0f,
    /** A half-folded display's hinge between left and right, which no tile crosses. */
    hinge: Rect? = null,
) {
    val columns: Int
    val cardWidth: Float
    val cardHeight: Float
    val contentHeight: Float
    private val gap: Float
    private val caption = CAPTION * density + extraCaption
    private val left: Float
    private val top: Float
    private val rightHalf: Float

    init {
        val available = max(1f, width - insets.left - insets.right)
        gap = (if (available >= 600 * density) 24 else 12) * density
        val capacity = if (isFoldable) {
            if (min(width, height) >= 600 * density) 3 else 2
        } else {
            (available / (290 * density)).toInt().coerceIn(2, 5)
        }
        val half = hinge?.let { min(it.left - insets.left, (width - insets.right).toInt() - it.right).toFloat() } ?: 0f
        if (half > 200 * density) {
            val side = max(1, capacity / 2)
            columns = side * 2
            cardWidth = max(1f, (half - (side + 1) * gap) / side)
            left = insets.left + gap
            rightHalf = checkNotNull(hinge).right + gap
        } else {
            columns = count.coerceIn(1, capacity)
            val cell = max(1f, (available - (columns + 1) * gap) / columns)
            cardWidth = if (columns == 1) min(cell, available * 0.67f) else cell
            val span = columns * (cardWidth + gap) - gap
            left = insets.left + (available - span) / 2
            rightHalf = left + (columns / 2) * (cardWidth + gap)
        }
        // The picture goes without the strip under the clock, so the tile does too, or the picture would lose its sides.
        val ratio = ((height - insets.top) / max(width, 1f)).coerceIn(0.72f, 1.4f)
        // The first two rows fit a short phone, with their titles and the bar.
        val room = height - insets.top - insets.bottom - gap - BAR * density
        val limit = if (available < 600 * density && columns == 2) room / 2 else room
        cardHeight = min((cardWidth * ratio).roundToInt().toFloat(), max(100 * density, floor(limit - caption)))
        val rows = (count + columns - 1) / columns
        val start = insets.top + gap
        contentHeight = max(height, start + rows * (cardHeight + caption) + insets.bottom + BAR * density)
        top = start + (CAPTION_TOP * density + extraCaption)
    }

    /** [scroll] is how far the grid is scrolled down. */
    fun place(index: Int, scroll: Float, pose: Pose) {
        val column = index % columns
        val half = columns / 2
        val x = if (column < half) left + column * (cardWidth + gap) else rightHalf + (column - half) * (cardWidth + gap)
        pose.x = x + cardWidth / 2
        pose.y = top + index / columns * (cardHeight + caption) + cardHeight / 2 - scroll
        pose.width = cardWidth
        pose.height = cardHeight
        pose.radius = RADIUS * density
        pose.angle = 0f
        pose.scale = 1f
        pose.alpha = 1f
        pose.caption = 1f
        pose.name = 1f
        pose.dim = 0f
        pose.shadow = 1f
        pose.tile = 1f
        pose.cross = 1f
        pose.titleRoom = Float.MAX_VALUE
    }

    /** The place nearest to a point of the window. */
    fun nearest(x: Float, y: Float, scroll: Float): Int {
        val pose = Pose()
        return (0 until count).minBy {
            place(it, scroll, pose)
            hypot(pose.x - x, pose.y - y)
        }
    }

    companion object {
        const val RADIUS = 16f

        /** The title's top above its tile. */
        const val CAPTION_TOP = 29f
        private const val CAPTION = 50f
        private const val BAR = 80f
    }
}

/** Where a tile under the finger goes among the other tabs, and whether it is pinned there. */
internal data class TileSpot(val place: Int, val isPinned: Boolean) {
    companion object {
        /**
         * At the place [nearest] to the finger. Among the pinned tabs the tile is pinned, among the others it is not. Right after
         * the pinned ones it may be either: pinned if it was, or came there from among them. Pinned private tabs come after the
         * other pinned ones.
         */
        fun at(nearest: Int, others: List<TabEntry>, tile: TabEntry, wasPinned: Boolean): TileSpot {
            val pins = others.count { it.isPinned }
            val isPinned = if (nearest == pins) wasPinned || tile.isPinned else nearest < pins
            if (!isPinned) return TileSpot(nearest, false)
            val open = others.count { it.isPinned && !it.isPrivate }
            return TileSpot(if (tile.isPrivate) nearest.coerceIn(open, pins) else nearest.coerceAtMost(open), true)
        }
    }
}
