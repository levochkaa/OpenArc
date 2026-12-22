package com.levochkaa.openarc.ui.switcher

import android.view.InputDevice
import android.view.MotionEvent
import android.view.VelocityTracker
import android.view.ViewConfiguration
import kotlin.math.abs
import kotlin.math.hypot

/** Tells apart the switcher's touches: a tap, a scroll, a card pulled away, a hold and two fingers. */
internal class TabTouch(private val switcher: TabSwitcher) {
    private enum class Mode { NONE, DOWN, SCROLL, CARD, PINCH }

    private val configuration = ViewConfiguration.get(switcher.context)
    private val slop = configuration.scaledTouchSlop
    private var mode = Mode.NONE
    private var tracker: VelocityTracker? = null
    private var card: TabCard? = null
    private var startX = 0f
    private var startY = 0f
    private var lastX = 0f
    private var lastY = 0f
    private var span = 0f
    private var pinchSpan = 0f
    private var caughtScroll = false

    private val hold = Runnable {
        val held = card
        if (mode == Mode.DOWN && held != null) {
            mode = Mode.NONE
            switcher.showMenu(held)
        }
    }
    private val rest = Runnable(switcher::settleRow)

    val isDragging: Boolean get() = mode == Mode.SCROLL

    fun onTouch(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> down(event)
            MotionEvent.ACTION_POINTER_DOWN -> if (event.pointerCount == 2 && mode != Mode.NONE) span = span(event)
            MotionEvent.ACTION_MOVE -> move(event)
            MotionEvent.ACTION_POINTER_UP -> if (mode == Mode.PINCH) end(cancelled = false) else pointerUp(event)
            MotionEvent.ACTION_UP -> end(cancelled = false)
            MotionEvent.ACTION_CANCEL -> end(cancelled = true)
        }
        return true
    }

    private fun down(event: MotionEvent) {
        cancel()
        if (!switcher.takesTouches) return
        startX = event.x
        startY = event.y
        card = switcher.cardAt(startX, startY)
        if (event.isFromSource(InputDevice.SOURCE_MOUSE) && event.buttonState and MotionEvent.BUTTON_SECONDARY != 0) {
            card?.let(switcher::showMenu)
            return
        }
        mode = Mode.DOWN
        span = 0f
        caughtScroll = switcher.catchScroll()
        tracker = VelocityTracker.obtain().apply { addMovement(event) }
        if (card != null && !caughtScroll) switcher.postDelayed(hold, ViewConfiguration.getLongPressTimeout().toLong())
    }

    private fun move(event: MotionEvent) {
        if (mode == Mode.NONE) return
        tracker?.addMovement(event)
        if (mode == Mode.PINCH) {
            if (event.pointerCount >= 2) switcher.pinch(span(event) / pinchSpan, middleX(event), middleY(event))
            return
        }
        if (event.pointerCount >= 2 && span > 0 && mode != Mode.CARD) {
            val now = span(event)
            // Spreading makes cards of the grid, closing makes a grid of the cards; the other way means nothing.
            if (if (switcher.isGrid) now - span > slop else span - now > slop) {
                leaveDown()
                mode = Mode.PINCH
                pinchSpan = now
                switcher.beginPinch(middleX(event), middleY(event))
                return
            }
        }
        val x = event.x
        val y = event.y
        when (mode) {
            Mode.DOWN -> begin(x, y)
            Mode.SCROLL -> switcher.scrollBy(x - lastX, y - lastY)
            Mode.CARD -> card?.let { switcher.drag(it, x - startX, y - startY) }
            else -> Unit
        }
        lastX = x
        lastY = y
    }

    private fun begin(x: Float, y: Float) {
        val across = abs(x - startX)
        val along = abs(y - startY)
        if (hypot(across, along) < slop) return
        leaveDown()
        val pulled = card?.takeIf { if (switcher.isGrid) across > along * 1.2f else along > across * 1.2f }
        if (pulled != null) {
            mode = Mode.CARD
            switcher.hold(pulled)
            switcher.lift(pulled)
        } else {
            mode = Mode.SCROLL
            switcher.beginScroll()
        }
        // From here on, so nothing jumps by the distance that told a drag from a tap.
        startX = x
        startY = y
    }

    /** Another finger goes on with the scroll from where it is. */
    private fun pointerUp(event: MotionEvent) {
        if (event.actionIndex != 0) return
        val x = event.getX(1)
        val y = event.getY(1)
        startX += x - lastX
        startY += y - lastY
        lastX = x
        lastY = y
        span = 0f
        tracker?.clear()
    }

    private fun end(cancelled: Boolean) {
        leaveDown()
        val ended = mode
        mode = Mode.NONE
        val velocity = tracker?.apply { computeCurrentVelocity(1000, configuration.scaledMaximumFlingVelocity.toFloat()) }
        val vx = if (cancelled) 0f else velocity?.xVelocity ?: 0f
        val vy = if (cancelled) 0f else velocity?.yVelocity ?: 0f
        tracker?.recycle()
        tracker = null
        when (ended) {
            Mode.DOWN -> if (!cancelled && !caughtScroll) switcher.tap(startX, startY)
            Mode.SCROLL -> switcher.endScroll(vx, vy)
            Mode.CARD -> card?.let { switcher.drop(it, lastX - startX, lastY - startY, vx, vy, cancelled) }
            Mode.PINCH -> switcher.endPinch(cancelled)
            Mode.NONE -> Unit
        }
        card = null
    }

    /** Forgets the finger, leaving the cards where they are. */
    fun cancel() {
        leaveDown()
        switcher.removeCallbacks(rest)
        mode = Mode.NONE
        card = null
        tracker?.recycle()
        tracker = null
    }

    private fun leaveDown() {
        switcher.removeCallbacks(hold)
    }

    /** A mouse wheel or a trackpad. */
    fun onWheel(event: MotionEvent): Boolean {
        if (event.actionMasked != MotionEvent.ACTION_SCROLL || !switcher.takesTouches) return false
        val vertical = -event.getAxisValue(MotionEvent.AXIS_VSCROLL) * configuration.scaledVerticalScrollFactor
        val horizontal = event.getAxisValue(MotionEvent.AXIS_HSCROLL) * configuration.scaledHorizontalScrollFactor * switcher.direction
        switcher.wheel(if (switcher.isGrid || abs(vertical) > abs(horizontal)) vertical else horizontal)
        switcher.removeCallbacks(rest)
        if (!switcher.isGrid) switcher.postDelayed(rest, 140)
        return true
    }

    private fun span(event: MotionEvent) = hypot(event.getX(1) - event.getX(0), event.getY(1) - event.getY(0)).coerceAtLeast(1f)

    private fun middleX(event: MotionEvent) = (event.getX(0) + event.getX(1)) / 2

    private fun middleY(event: MotionEvent) = (event.getY(0) + event.getY(1)) / 2
}
