package com.levochkaa.openarc.ui.shell

import android.animation.Animator
import android.content.Context
import android.os.SystemClock
import android.view.ViewGroup
import com.levochkaa.openarc.engine.PageEngine
import com.levochkaa.openarc.engine.PageScroll
import com.levochkaa.openarc.ui.kit.Curves
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.kit.dp
import kotlin.math.roundToInt

/** A bar at the window's bottom that scrolling takes down. */
abstract class SlidingBar(context: Context) : ViewGroup(context) {
    /** How far it has slid toward its strip, 0 to 1. */
    abstract var collapse: Float

    /** It shrinks into a pill, which is a longer way than it goes down. */
    abstract val leavesPill: Boolean
}

/** The window a [SlidingBar] belongs to. */
internal interface BarHost {
    val engine: PageEngine
    val stage: PageStage

    /** The page and its bar are what the window shows. */
    val isBrowsing: Boolean

    /** Something that grew out of the bar stands over it. */
    val isBarTaken: Boolean
    val showsWebPage: Boolean

    /** Whether scrolling may take the bar down on this page. */
    val collapsesBar: Boolean

    /** The bar takes this many pixels of the page now. */
    fun barMoved(height: Int)
}

/**
 * Where the bar stands. It slides into a strip and back with the page's scrolling, and the page ends where it begins, so
 * a site's own footer rides along.
 */
internal class BarMotion(private val bar: SlidingBar, private val window: BarHost) {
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

    private var atTop = true
    private val snap = Runnable(::settle)
    private val engine get() = window.engine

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
        scrolling.carry(scroll.isTouching || window.stage.isTouched, SystemClock.uptimeMillis())
        atTop = scroll.atTop
        if (engine.movesBar) return
        val movement = scrolling.move(scroll.offset)
        if (!window.isBrowsing || !scrolling.isCarried) return
        if (scroll.atTop || !window.collapsesBar) return expand()
        if (movement != 0f) {
            stop()
            // The floating bar only shrinks into its pill, over a longer way than it has to go.
            val travel = (expanded - collapsed).coerceAtLeast(if (bar.leavesPill) bar.dp(64) else 1)
            place((hidden + movement / travel).coerceIn(0f, 1f))
        }
        scheduleSnap()
    }

    /** The engine took the bar [down] with its page, by these pixels. */
    fun carried(down: Int) {
        if (!window.isBrowsing) return
        stop()
        val share = (down.toFloat() / (expanded - collapsed).coerceAtLeast(1)).coerceIn(0f, 1f)
        if (share != hidden) place(share)
    }

    /** Another page shows: its scrolling starts over with the whole bar. */
    fun reset() {
        scrolling.reset(0)
        atTop = true
        show()
    }

    /** A finger let go of a page held still still owes the bar its place, and at the top all of it: nothing scrolls there. */
    fun touchEnded() {
        if (atTop && window.isBrowsing) expand() else scheduleSnap()
    }

    private fun scheduleSnap() {
        bar.removeCallbacks(snap)
        if (hidden > 0f && hidden < 1f && !engine.movesBar) bar.postDelayed(snap, 100)
    }

    private fun settle() {
        if (window.stage.isTouched || hidden <= 0f || hidden >= 1f || window.isBarTaken) return
        slide.snapTo(hidden)
        slide.animateTo(scrolling.rest(hidden), Spring(0.18f), threshold = 0.001f)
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
        scrolling.letGo()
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
