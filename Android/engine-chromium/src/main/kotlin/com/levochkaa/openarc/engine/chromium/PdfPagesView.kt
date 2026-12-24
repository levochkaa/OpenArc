package com.levochkaa.openarc.engine.chromium

import android.animation.ValueAnimator
import android.annotation.SuppressLint
import android.content.Context
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.view.GestureDetector
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.OverScroller
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sqrt

/**
 * Shows the pages [PdfReader] draws: they scroll, fling and zoom by pinch and double tap. A page is drawn once as wide
 * as the view, and the part on screen again, sharp, once a zoom ends.
 */
internal class PdfPagesView(context: Context) : View(context) {
    /** A part of a page. [place] is on the page, in the layout's pixels from its corner. */
    private class Part(val bitmap: Bitmap, val place: RectF)

    private val density = resources.displayMetrics.density
    private var reader: PdfReader? = null
    private var layout: PdfLayout? = null
    private val pictures = HashMap<Int, Bitmap>()
    private val details = HashMap<Int, Part>()
    private val asked = HashSet<Int>()

    private var zoom = 1f
    /** The view's corner on the zoomed pages, in pixels. */
    private var x = 0f
    private var y = 0f

    @Volatile private var wanted = IntRange.EMPTY
    /** Another place or zoom makes sharp parts asked for earlier useless. */
    @Volatile private var turn = 0

    private val scroller = OverScroller(context)
    private var zooming: ValueAnimator? = null
    private val paper = Paint().apply { color = Color.WHITE }
    private val smooth = Paint(Paint.FILTER_BITMAP_FLAG)
    private val place = RectF()

    /** Between two fingers at the last event, or 0. Android's own detector waits until they are 27 mm apart. */
    private var span = 0f

    private val gestures = GestureDetector(context, object : GestureDetector.SimpleOnGestureListener() {
        override fun onDown(e: MotionEvent): Boolean {
            scroller.forceFinished(true)
            zooming?.cancel()
            return true
        }

        override fun onScroll(e1: MotionEvent?, e2: MotionEvent, distanceX: Float, distanceY: Float): Boolean {
            moveBy(distanceX, distanceY)
            return true
        }

        override fun onFling(e1: MotionEvent?, e2: MotionEvent, velocityX: Float, velocityY: Float): Boolean {
            scroller.fling(x.toInt(), y.toInt(), -velocityX.toInt(), -velocityY.toInt(), 0, maxX.toInt(), 0, maxY.toInt())
            postInvalidateOnAnimation()
            return true
        }

        /** On the way up: the second touch would end the zooming it starts. */
        override fun onDoubleTapEvent(e: MotionEvent): Boolean {
            if (e.actionMasked != MotionEvent.ACTION_UP) return false
            val from = zoom
            val to = if (zoom > 1.05f) 1f else 2.5f
            zooming = ValueAnimator.ofFloat(from, to).apply {
                addUpdateListener { zoomTo(it.animatedValue as Float, e.x, e.y) }
                start()
            }
            return true
        }
    })

    init {
        isFocusable = true
        isFocusableInTouchMode = true
        // It would gray the whole page.
        defaultFocusHighlightEnabled = false
        isVerticalScrollBarEnabled = true
        verticalScrollbarThumbDrawable = GradientDrawable().apply {
            setColor(0x80808080.toInt())
            cornerRadius = 2 * density
            setSize((4 * density).toInt(), 0)
        }
        scrollBarSize = (4 * density).toInt()
        colorBackground(resources.configuration)
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        colorBackground(newConfig)
    }

    private fun colorBackground(configuration: Configuration) {
        val isDark = configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
        setBackgroundColor(if (isDark) 0xFF1C1C1E.toInt() else 0xFFE5E5EA.toInt())
    }

    fun show(reader: PdfReader, pages: Int) {
        clear()
        this.reader = reader
        layout = PdfLayout(pages, 8 * density).apply { setWidth(this@PdfPagesView.width) }
        refresh()
    }

    fun clear() {
        reader = null
        layout = null
        pictures.clear()
        details.clear()
        asked.clear()
        turn++
        scroller.forceFinished(true)
        zoom = 1f
        x = 0f
        y = 0f
        invalidate()
    }

    fun zoomBy(factor: Float) = zoomTo(zoom * factor, width / 2f, height / 2f)

    fun resetZoom() = zoomTo(1f, width / 2f, height / 2f)

    // Moving

    private val maxX get() = max(0f, width * zoom - width)
    private val maxY get() = max(0f, (layout?.height ?: 0f) * zoom - height)

    private fun moveTo(x: Float, y: Float) {
        val newX = x.coerceIn(0f, maxX)
        val newY = y.coerceIn(0f, maxY)
        if (newX == this.x && newY == this.y) return
        this.x = newX
        this.y = newY
        awakenScrollBars()
        moved()
    }

    private fun moveBy(x: Float, y: Float) = moveTo(this.x + x, this.y + y)

    /** Keeps what is at [focusX] and [focusY] there. */
    private fun zoomTo(zoom: Float, focusX: Float, focusY: Float) {
        val new = zoom.coerceIn(1f, MAX_ZOOM)
        if (new == this.zoom) return
        val change = new / this.zoom
        this.zoom = new
        x = ((x + focusX) * change - focusX).coerceIn(0f, maxX)
        y = ((y + focusY) * change - focusY).coerceIn(0f, maxY)
        moved()
    }

    private fun moved() {
        postInvalidateOnAnimation()
        turn++
        refresh()
        removeCallbacks(sharpen)
        postDelayed(sharpen, 120)
    }

    override fun computeScroll() {
        if (scroller.computeScrollOffset()) {
            moveTo(scroller.currX.toFloat(), scroller.currY.toFloat())
            postInvalidateOnAnimation()
        }
    }

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) requestFocus()
        pinch(event)
        gestures.onTouchEvent(event)
        return true
    }

    private fun pinch(event: MotionEvent) {
        val isPinch = event.pointerCount == 2 && event.actionMasked.let { it == MotionEvent.ACTION_MOVE || it == MotionEvent.ACTION_POINTER_DOWN }
        val span = if (isPinch) hypot(event.getX(0) - event.getX(1), event.getY(0) - event.getY(1)).coerceAtLeast(24 * density) else 0f
        if (span > 0f && this.span > 0f) {
            zoomTo(zoom * span / this.span, (event.getX(0) + event.getX(1)) / 2, (event.getY(0) + event.getY(1)) / 2)
        }
        this.span = span
    }

    override fun onGenericMotionEvent(event: MotionEvent): Boolean {
        if (event.actionMasked != MotionEvent.ACTION_SCROLL || !event.isFromSource(InputDevice.SOURCE_CLASS_POINTER)) {
            return super.onGenericMotionEvent(event)
        }
        val turns = event.getAxisValue(MotionEvent.AXIS_VSCROLL)
        val sideways = event.getAxisValue(MotionEvent.AXIS_HSCROLL)
        val step = ViewConfiguration.get(context).scaledVerticalScrollFactor
        scroller.forceFinished(true)
        if (event.metaState and KeyEvent.META_CTRL_ON != 0) {
            zoomTo(zoom * if (turns > 0) 1.1f else 1 / 1.1f, event.x, event.y)
        } else {
            moveBy(sideways * step, -turns * step)
        }
        return true
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        val screen = height * 0.9f
        val line = 60 * density
        when (keyCode) {
            KeyEvent.KEYCODE_PAGE_DOWN -> moveBy(0f, screen)
            KeyEvent.KEYCODE_PAGE_UP -> moveBy(0f, -screen)
            KeyEvent.KEYCODE_SPACE -> moveBy(0f, if (event.isShiftPressed) -screen else screen)
            KeyEvent.KEYCODE_DPAD_DOWN -> moveBy(0f, line)
            KeyEvent.KEYCODE_DPAD_UP -> moveBy(0f, -line)
            KeyEvent.KEYCODE_DPAD_RIGHT -> moveBy(line, 0f)
            KeyEvent.KEYCODE_DPAD_LEFT -> moveBy(-line, 0f)
            KeyEvent.KEYCODE_MOVE_HOME -> moveTo(x, 0f)
            KeyEvent.KEYCODE_MOVE_END -> moveTo(x, maxY)
            else -> return super.onKeyDown(keyCode, event)
        }
        return true
    }

    override fun computeVerticalScrollRange() = ((layout?.height ?: 0f) * zoom).toInt()
    override fun computeVerticalScrollOffset() = y.toInt()
    override fun computeVerticalScrollExtent() = height
    override fun computeHorizontalScrollRange() = (width * zoom).toInt()
    override fun computeHorizontalScrollOffset() = x.toInt()
    override fun computeHorizontalScrollExtent() = width

    override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
        super.onInitializeAccessibilityNodeInfo(info)
        info.isScrollable = maxY > 0
        if (y < maxY) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_FORWARD)
        if (y > 0) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_BACKWARD)
    }

    override fun performAccessibilityAction(action: Int, arguments: Bundle?): Boolean {
        when (action) {
            AccessibilityNodeInfo.ACTION_SCROLL_FORWARD -> moveBy(0f, height * 0.9f)
            AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD -> moveBy(0f, -height * 0.9f)
            else -> return super.performAccessibilityAction(action, arguments)
        }
        return true
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        // Their places are in the old width.
        if (w != oldw) details.clear()
        keepPlace { it.setWidth(w) }
    }

    /** The text at the top of the screen stays there while the pages get their sizes. */
    private fun keepPlace(change: (PdfLayout) -> Unit) {
        val layout = layout ?: return
        val anchor = if (layout.width > 0) layout.anchor(y / zoom) else null
        change(layout)
        if (anchor != null) y = (layout.position(anchor) * zoom).coerceIn(0f, maxY)
        x = x.coerceIn(0f, maxX)
        moved()
    }

    // Drawing

    private fun visiblePages(): IntRange {
        val layout = layout?.takeIf { it.width > 0 && height > 0 } ?: return IntRange.EMPTY
        return layout.page(y / zoom)..layout.page((y + height) / zoom)
    }

    /** Asks for the pages on screen and their neighbors. */
    private fun refresh() {
        val layout = layout ?: return
        val visible = visiblePages()
        if (visible.isEmpty()) return
        val near = max(0, visible.first - 1)..min(layout.count - 1, visible.last + 1)
        wanted = near
        pictures.keys.removeAll { it !in near.first - 1..near.last + 1 }
        details.keys.removeAll { it !in visible }
        for (page in visible) ask(page, layout)
        for (page in near) ask(page, layout)
    }

    private fun ask(page: Int, layout: PdfLayout) {
        val size = layout.size(page)
        val scale = size?.let { baseScale(it, layout.width) }
        val width = if (size == null || scale == null) 0 else (size.width * scale).roundToInt().coerceAtLeast(1)
        if (width > 0 && pictures[page]?.width == width || !asked.add(page)) return
        val height = if (size == null || scale == null) 0 else (size.height * scale).roundToInt().coerceAtLeast(1)
        reader?.render(PdfArea(page, scale ?: 1f, 0, 0, width, height), { page in wanted }) { drawn, bitmap ->
            if (this.layout !== layout) return@render
            // One that cannot be drawn stays white, and is not asked for again.
            if (drawn == PdfReader.NO_PAGE) return@render
            asked -= page
            if (drawn == null) return@render refresh()
            if (bitmap != null) {
                pictures[page] = bitmap
                invalidate()
            } else if (size == null) {
                keepPlace { it.setSize(page, drawn) }
            }
        }
    }

    /** As wide as the view, but for a page whose picture would take too much memory. */
    private fun baseScale(size: PdfPageSize, width: Int): Float {
        val scale = width.toFloat() / size.width.coerceAtLeast(1)
        return scale * min(1f, sqrt(MAX_PIXELS / (size.width * scale * size.height * scale)))
    }

    private val sharpen = Runnable {
        val layout = layout ?: return@Runnable
        if (span > 0f || zooming?.isRunning == true || !scroller.isFinished) return@Runnable moved()
        val turn = turn
        val width = layout.width
        for (page in visiblePages()) {
            val size = layout.size(page) ?: continue
            val scale = layout.width * zoom / size.width.coerceAtLeast(1)
            if (scale < baseScale(size, layout.width) * 1.05f) {
                if (details.remove(page) != null) invalidate()
                continue
            }
            // The page's pixels at this zoom that are on screen.
            val top = layout.top(page) * zoom
            val left = floor(x).toInt()
            val from = floor(max(0f, y - top)).toInt()
            val right = ceil(min(size.width * scale, x + width)).toInt()
            val to = ceil(min(size.height * scale, y + height - top)).toInt()
            if (right <= left || to <= from) continue
            reader?.render(PdfArea(page, scale, left, from, right - left, to - from), { this.turn == turn }) { _, bitmap ->
                if (bitmap == null || this.layout !== layout || layout.width != width) return@render
                val zoom = scale * size.width / width
                details[page] = Part(bitmap, RectF(left / zoom, from / zoom, right / zoom, to / zoom))
                invalidate()
            }
        }
    }

    override fun onDraw(canvas: Canvas) {
        val layout = layout ?: return
        canvas.save()
        canvas.translate(-x, -y)
        canvas.scale(zoom, zoom)
        for (page in visiblePages()) {
            layout.place(page, place)
            canvas.drawRect(place, paper)
            pictures[page]?.let { canvas.drawBitmap(it, null, place, smooth) }
            details[page]?.let {
                place.set(it.place)
                place.offset(0f, layout.top(page))
                canvas.drawBitmap(it.bitmap, null, place, smooth)
            }
        }
        canvas.restore()
    }

    override fun onDetachedFromWindow() {
        super.onDetachedFromWindow()
        zooming?.cancel()
        scroller.forceFinished(true)
        removeCallbacks(sharpen)
    }

    private companion object {
        const val MAX_ZOOM = 8f
        const val MAX_PIXELS = 6_000_000f
    }
}
