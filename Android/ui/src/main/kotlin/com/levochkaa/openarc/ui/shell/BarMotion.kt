package com.levochkaa.openarc.ui.shell

import android.animation.Animator
import android.os.SystemClock
import com.levochkaa.openarc.engine.PageScroll
import com.levochkaa.openarc.ui.kit.Curves
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.kit.dp
import kotlin.math.roundToInt

/**
 * Where the bar stands. It slides into a strip and back with the page's scrolling, and the page ends where it begins, so
 * a site's own footer rides along.
 */
internal class BarMotion(private val window: BrowserWindow) {
    private val bar = window.bar
    private val scrolling = BarScrolling(bar.dp(7f))
    private var expanded = 0
    private var collapsed = 0

    /** The bar's share of the way down. */
    var hidden = 0f
        private set

    /** Pixels the bar is still below its place, on its way in under a new page. */
    var entryDrop = 0f
        set(value) {
            field = value
            place(hidden)
        }
    private val slide = SpringValue(0f, ::place)
    private var expanding: Animator? = null

    /** The finger, or the fling it left behind, moves the page: scripts that scroll leave the bar alone. */
    private var isCarried = false
    private var lastScroll = 0L
    private var atTop = true
    private val snap = Runnable(::snapBack)
    private val engine get() = window.workspace.engine

    /** The bar's top edge in the window. */
    val top: Float get() = bar.top + bar.translationY

    fun setHeights(expanded: Int, collapsed: Int) {
        this.expanded = expanded
        this.collapsed = collapsed
        place(hidden)
    }

    private fun place(share: Float) {
        hidden = share
        bar.collapse = share
        move(share)
    }

    private fun move(share: Float) {
        val slid = share * (expanded - collapsed)
        bar.translationY = slid + entryDrop
        window.barMoved((expanded - slid).roundToInt())
    }

    fun scrolled(scroll: PageScroll) {
        val now = SystemClock.uptimeMillis()
        isCarried = scroll.isTouching || window.stage.isTouched || isCarried && now - lastScroll < 200
        lastScroll = now
        atTop = scroll.atTop
        if (engine.movesBar) return
        val movement = scrolling.move(scroll.offset)
        if (window.mode != BrowserWindow.Mode.BROWSING || !isCarried) return
        if (scroll.atTop || !window.collapsesBar) return expand()
        if (movement != 0f) {
            stop()
            place((hidden + movement / (expanded - collapsed).coerceAtLeast(1)).coerceIn(0f, 1f))
        }
        scheduleSnap()
    }

    /** The engine took the bar [down] with its page, by these pixels. */
    fun carried(down: Int) {
        if (window.mode != BrowserWindow.Mode.BROWSING) return
        stop()
        val share = (down.toFloat() / (expanded - collapsed).coerceAtLeast(1)).coerceIn(0f, 1f)
        if (share != hidden) place(share)
    }

    /** Another page shows: its scrolling starts over with the whole bar. */
    fun reset() {
        scrolling.reset(0)
        isCarried = false
        atTop = true
        show()
    }

    /** A finger let go of a page held still still owes the bar its place, and at the top all of it: nothing scrolls there. */
    fun touchEnded() {
        if (atTop && window.mode == BrowserWindow.Mode.BROWSING) expand() else scheduleSnap()
    }

    private fun scheduleSnap() {
        bar.removeCallbacks(snap)
        if (hidden > 0f && hidden < 1f && !engine.movesBar) bar.postDelayed(snap, 100)
    }

    private fun snapBack() {
        if (window.stage.isTouched || hidden <= 0f || hidden >= 1f || window.panels.isOpen) return
        slide.snapTo(hidden)
        slide.animateTo(0f, Spring(0.18f), threshold = 0.001f)
    }

    private fun stop() {
        slide.stop()
        expanding?.cancel()
        expanding = null
        bar.removeCallbacks(snap)
    }

    /** The whole bar at once. */
    fun show() {
        stop()
        if (engine.movesBar) engine.showBar(isAnimated = false)
        if (hidden != 0f) place(0f)
    }

    /** The bar comes back a little ahead of its controls. */
    fun expand() {
        if (hidden == 0f || expanding != null) return
        if (engine.movesBar && window.showsWebPage) return engine.showBar(isAnimated = true)
        stop()
        val from = hidden
        expanding = animate(0.12f, Curves.linear, onEnd = {
            expanding = null
        }) {
            hidden = from * (1 - it)
            bar.collapse = hidden
            move(from * (1 - Curves.easeOut.getInterpolation((it * 0.12f / 0.09f).coerceAtMost(1f))))
        }
    }
}
