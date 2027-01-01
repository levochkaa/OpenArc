package com.levochkaa.openarc.ui.shell

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Outline
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import android.util.Size
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewOutlineProvider
import android.widget.FrameLayout
import com.levochkaa.openarc.engine.PageLayer
import com.levochkaa.openarc.engine.PageState
import com.levochkaa.openarc.ui.kit.GlassBackdrop
import com.levochkaa.openarc.ui.kit.frame
import kotlin.math.hypot
import kotlin.math.roundToInt

/**
 * The page's place: the engine's view or a chat, the bands of the page's color beside the cutout, under the status bar
 * and under the bar, and what stands in for a page that did not load. It shrinks into a card as one, behind search and in flights.
 */
@SuppressLint("ViewConstructor")
class PageStage(context: Context, private val page: View) : FrameLayout(context) {
    val loadError = LoadErrorView(context).apply { visibility = GONE }
    val notice = NoticeView(context).apply { visibility = GONE }
    val refresh = RefreshRing(context)
    private val chats = FrameLayout(context)
    private val pages = GlassBackdrop(context).apply { addView(page, frame()) }
    private val statusBand = View(context)
    private var statusBlur: StatusBlur? = null
    private val leftBand = View(context)
    private val rightBand = View(context)
    private val floor = View(context).apply { visibility = GONE }
    private val cover = PageCover(context).apply { visibility = GONE }
    private val dimming = View(context).apply {
        setBackgroundColor(Color.BLACK)
        alpha = 0f
    }

    private val insets = Rect()

    /** Pixels cut off the top of the card, where the status bar's band was. */
    private var cut = 0f
    private var radius = 0f

    init {
        for (view in listOf(pages, cover, floor, statusBand, leftBand, rightBand, refresh, chats, loadError, notice, dimming)) addView(view, frame())
        for (view in listOf(cover, floor, statusBand, leftBand, rightBand, refresh, dimming)) {
            view.importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        }
        outlineProvider = object : ViewOutlineProvider() {
            override fun getOutline(view: View, outline: Outline) =
                outline.setRoundRect(0, cut.roundToInt(), view.width, view.height, radius)
        }
    }

    var dim: Float
        get() = dimming.alpha
        set(value) {
            dimming.alpha = value
            dimming.visibility = if (value > 0f) VISIBLE else GONE
        }

    /** How much [cover]'s picture hides of the page. */
    var coverAlpha: Float
        get() = if (cover.visibility == VISIBLE) cover.alpha else 0f
        set(value) {
            cover.alpha = value
            if (value > 0f) return
            cover.visibility = GONE
            cover.show(null, 0)
        }

    /**
     * Puts [picture], of the page about to show, over [blank] in its place until the engine has drawn it. A page that has
     * not drawn anywhere yet has none.
     */
    fun cover(picture: Bitmap?, blank: Int) {
        cover.show(picture, blank)
        cover.alpha = 1f
        cover.visibility = VISIBLE
    }

    /** Between the bands at the sides and under the one at the top. */
    val pageSize: Size get() = Size(width - insets.left - insets.right, height - insets.top)
    val pageLeft: Int get() = insets.left
    val pageTop: Int get() = insets.top

    var showsPage = false
        set(value) {
            field = value
            page.visibility = if (value) VISIBLE else INVISIBLE
            for (band in listOf(statusBand, leftBand, rightBand)) band.visibility = page.visibility
            if (!value) floor.visibility = GONE
            placeStatus()
        }

    // Under the status bar

    /** The layer the page shows in, for the glass under the clock. */
    fun setLayer(layer: PageLayer) {
        pages.layer = layer
        val told = layer.onPicture
        layer.onPicture = {
            told()
            pages.invalidateGlass()
        }
    }

    /** The page shows behind the status bar once it has scrolled there, under a blur in place of the band. */
    var showsBehindStatus = false
        set(value) {
            if (field == value) return
            field = value
            statusBlur?.let(::removeView)
            statusBlur = if (value) StatusBlur(context, pages).also { addView(it, indexOfChild(statusBand), frame()) } else null
            placeStatus()
        }

    private var shown: PageState? = null
    private var offset = 0

    /** [page] shows, scrolled by [offset] pixels. */
    fun setScroll(page: PageState?, offset: Int) {
        shown = page
        this.offset = offset
        placeStatus()
    }

    /** What the clock stands on is the page. */
    val isPageUnderClock: Boolean get() = showsPage && showsBehindStatus && gap < insets.top / 2f

    private val gap: Int get() = shown?.takeIf { showsBehindStatus }?.statusGap(insets.top, offset) ?: insets.top

    private fun placeStatus() {
        val covered = insets.top - gap
        statusBand.translationY = -covered.toFloat()
        statusBlur?.visibility = if (showsPage && covered > 0) VISIBLE else GONE
    }

    fun setColors(status: Int, side: Int?) {
        statusBand.setBackgroundColor(status)
        for (band in listOf(leftBand, rightBand)) band.setBackgroundColor(side ?: status)
    }

    /**
     * A PDF ends where the bar begins, and so does what a site holds at its bottom edge: its [color] goes on under the bar,
     * [height] from the bottom. Behind a site's own the page would show, which stands still while a viewer over it scrolls.
     */
    fun setFloor(color: Int?, height: Int, movesWithBar: Boolean) {
        floor.visibility = if (color != null && showsPage) VISIBLE else GONE
        if (color != null) floor.setBackgroundColor(color)
        floorMoves = movesWithBar
        placeFloor(height)
        if (floorHeight == height) return
        floorHeight = height
        requestLayout()
    }

    private var floorHeight = 0
    private var floorMoves = false
    private var barRoom = 0

    /** The bar covers this many pixels of the page now. */
    fun setBarRoom(height: Int) {
        barRoom = height
        placeFloor(floorHeight)
    }

    private fun placeFloor(height: Int) {
        floor.translationY = if (floorMoves) (height - barRoom).coerceAtLeast(0).toFloat() else 0f
    }

    /** Room the bands fill at the top and the sides; [middle] is what the words of a notice keep clear of. */
    fun setInsets(left: Int, top: Int, right: Int, middle: Rect) {
        loadError.setInsets(middle)
        notice.setInsets(middle)
        refresh.top = top.toFloat()
        if (insets.left == left && insets.top == top && insets.right == right) return
        insets.set(left, top, right, 0)
        placeStatus()
        requestLayout()
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        super.onLayout(changed, left, top, right, bottom)
        val width = right - left
        val height = bottom - top
        statusBand.layout(0, 0, width, insets.top)
        statusBlur?.layout(0, 0, width, insets.top)
        floor.layout(0, height - floorHeight, width, height)
        cover.layout(insets.left, insets.top, width - insets.right, height)
        leftBand.layout(0, 0, insets.left, height)
        rightBand.layout(width - insets.right, 0, width, height)
    }

    fun showChat(chat: View?) {
        chats.removeAllViews()
        chat?.let { chats.addView(it, frame()) }
    }

    /** The page [scale] times its size with its middle moved by ([x], [y]) and its corners [radius] round on the screen. */
    fun setCard(scale: Float, x: Float = 0f, y: Float = 0f, radius: Float = 0f, cut: Float = 0f) {
        scaleX = scale
        scaleY = scale
        translationX = x
        translationY = y
        val inner = radius / scale
        if (inner == this.radius && cut == this.cut) return
        this.radius = inner
        this.cut = cut
        clipToOutline = inner > 0f || cut > 0f
        invalidateOutline()
    }

    // Fingers

    /** Two fingers closing on a page at its smallest, which the page itself has no use for. */
    interface Pinch {
        /** The second finger came down. */
        fun prepare()

        /** False while the page has not left the fingers to the browser: it may zoom a map with them. */
        val isFree: Boolean

        fun begin(x: Float, y: Float): Boolean

        fun move(scale: Float, x: Float, y: Float)

        fun end(isCancelled: Boolean)
    }

    var pinch: Pinch? = null
    var onTouchEnd: () -> Unit = {}
    var isTouched = false
        private set
    private val slop = ViewConfiguration.get(context).scaledTouchSlop
    private var firstSpan = 0f
    private var isPinching = false
    private var isPinchRefused = false

    /** Not in [onInterceptTouchEvent]: a page that follows the fingers itself keeps its parents from intercepting. */
    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        val action = event.actionMasked
        val ends = action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL
        if (action == MotionEvent.ACTION_DOWN) {
            isTouched = true
            isPinching = false
            isPinchRefused = false
        }
        val wasPinching = isPinching
        trackPinch(event, action, ends)
        val isHandled = if (wasPinching || isPinching) true else super.dispatchTouchEvent(event)
        if (ends) {
            isTouched = false
            onTouchEnd()
        }
        return isHandled
    }

    private fun trackPinch(event: MotionEvent, action: Int, ends: Boolean) {
        if (action == MotionEvent.ACTION_POINTER_DOWN && event.pointerCount == 2) {
            firstSpan = span(event)
            pinch?.prepare()
        }
        if (isPinching && (ends || action == MotionEvent.ACTION_POINTER_UP && event.pointerCount == 2)) {
            isPinching = false
            isPinchRefused = true
            pinch?.end(isCancelled = action == MotionEvent.ACTION_CANCEL)
        }
        if (action != MotionEvent.ACTION_MOVE || event.pointerCount < 2 || isPinchRefused) return
        val span = span(event)
        val x = (event.getX(0) + event.getX(1)) / 2
        val y = (event.getY(0) + event.getY(1)) / 2
        if (isPinching) {
            pinch?.move(span / firstSpan.coerceAtLeast(1f), x, y)
        } else if (span > firstSpan + slop) {
            isPinchRefused = true
        } else if (span < firstSpan - slop && pinch?.isFree == true) {
            isPinching = pinch?.begin(x, y) == true
            isPinchRefused = !isPinching
            firstSpan = span
            if (!isPinching) return
            val cancel = MotionEvent.obtain(event)
            cancel.action = MotionEvent.ACTION_CANCEL
            super.dispatchTouchEvent(cancel)
            cancel.recycle()
        }
    }

    private fun span(event: MotionEvent) = hypot(event.getX(0) - event.getX(1), event.getY(0) - event.getY(1))

    val isWhole: Boolean get() = scaleX == 1f && translationX == 0f && translationY == 0f
}

/** A page's picture as wide as this view, over a plain color. */
private class PageCover(context: Context) : View(context) {
    private val paint = Paint(Paint.FILTER_BITMAP_FLAG)
    private val area = RectF()
    private var color = 0
    private var picture: Bitmap? = null

    fun show(picture: Bitmap?, color: Int) {
        this.picture = picture
        this.color = color
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        canvas.drawColor(color)
        val picture = picture ?: return
        area.set(0f, 0f, width.toFloat(), picture.height * width.toFloat() / picture.width)
        canvas.drawBitmap(picture, null, area, paint)
    }
}
