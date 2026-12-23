package com.levochkaa.openarc.engine.webview

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Point
import android.text.InputType
import android.view.MotionEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.webkit.WebView
import com.levochkaa.openarc.engine.PageScroll

/** A WebView that tells where it is scrolled and how far a finger pulls it down past its top. */
@SuppressLint("ViewConstructor")
internal class PageWebView(context: Context, private val events: Events) : WebView(context) {
    interface Events {
        fun onScroll()

        fun onPull(distance: Float, released: Boolean)

        fun onPasswordField()
    }

    private var isTouching = false
    private var touchY = 0f

    /** Where the finger is, in this view. */
    var lastTouch = Point()
        private set

    /** Where on the screen the pull began; null while the page scrolls itself. */
    private var pullStart: Float? = null

    /** A long press was answered: the finger that goes on belongs to its menu. */
    private var isLongPressed = false

    init {
        // The browser draws the pull itself.
        overScrollMode = View.OVER_SCROLL_NEVER
    }

    val pageScroll get() = PageScroll(scrollY, computeVerticalScrollRange(), computeVerticalScrollExtent(), isTouching)

    override fun onScrollChanged(left: Int, top: Int, oldLeft: Int, oldTop: Int) {
        super.onScrollChanged(left, top, oldLeft, oldTop)
        events.onScroll()
    }

    override fun onCreateInputConnection(info: EditorInfo): InputConnection? = super.onCreateInputConnection(info).also {
        if (info.inputType and InputType.TYPE_MASK_VARIATION == InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD) events.onPasswordField()
    }

    override fun performLongClick(): Boolean = super.performLongClick().also { isLongPressed = it }

    /** WebView reports here what neither the page nor a scroller in it took. */
    override fun overScrollBy(
        deltaX: Int, deltaY: Int, scrollX: Int, scrollY: Int, scrollRangeX: Int, scrollRangeY: Int,
        maxOverScrollX: Int, maxOverScrollY: Int, isTouchEvent: Boolean,
    ): Boolean {
        if (deltaY < 0 && this.scrollY == 0 && isTouching && !isLongPressed && pullStart == null) pullStart = touchY
        return super.overScrollBy(
            deltaX, deltaY, scrollX, scrollY, scrollRangeX, scrollRangeY, maxOverScrollX, maxOverScrollY, isTouchEvent,
        )
    }

    // The page's own clicks are WebView's; a pull is never one.
    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(event: MotionEvent): Boolean {
        // The view moves with the pull, so only the screen's coordinates are steady.
        touchY = event.rawY
        lastTouch = Point(event.x.toInt(), event.y.toInt())
        val pulled = pullStart?.let { event.rawY - it }
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                isTouching = true
                isLongPressed = false
                pullStart = null
            }
            MotionEvent.ACTION_MOVE -> if (pulled != null) {
                events.onPull(pulled.coerceAtLeast(0f), released = false)
                if (pulled > 0) return true
                // The page saw nothing since the pull began here, so it scrolls on from the same point.
                pullStart = null
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                isTouching = false
                if (pulled != null) {
                    pullStart = null
                    val cancel = MotionEvent.obtain(event).apply { action = MotionEvent.ACTION_CANCEL }
                    super.onTouchEvent(cancel)
                    cancel.recycle()
                    val isLifted = event.actionMasked == MotionEvent.ACTION_UP
                    events.onPull(if (isLifted) pulled.coerceAtLeast(0f) else 0f, released = true)
                    return true
                }
                events.onScroll()
            }
        }
        return super.onTouchEvent(event)
    }
}
