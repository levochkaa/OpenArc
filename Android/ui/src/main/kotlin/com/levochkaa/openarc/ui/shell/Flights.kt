package com.levochkaa.openarc.ui.shell

import android.graphics.Bitmap
import android.graphics.Rect
import android.os.SystemClock
import android.view.View
import com.levochkaa.openarc.ui.kit.Curves
import com.levochkaa.openarc.ui.kit.Palette
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.lerp

/** The page's own ways in and out: a new tab that comes up after search, and one a page opened over itself. */
internal class Flights(private val window: BrowserWindow) {
    private val stage = window.stage
    private val view = window.view

    /** Flights in the air; the backdrop shows behind them. */
    private var count = 0
    val isActive: Boolean get() = count > 0

    /** The page is out of sight until its own flight begins. */
    var hidesPage = false
        private set

    /** Of the newest flight; an older one stops moving the page. */
    private var turn = 0
    private val rise = SpringValue(0f) { stage.setCard(1f, y = it) }
    private val growth = SpringValue(1f) { stage.setCard(it, radius = view.dp(40f) * ((1 - it) / (1 - SMALL)).coerceIn(0f, 1f)) }

    private class Preview(val picture: Bitmap?, val isWhole: Boolean)

    private var preview: Preview? = null

    /**
     * Runs [open], whose new tab takes the page of a link's preview, [picture] its last frame. The engine draws that page
     * a third of a second later; until then the picture stands in for it when it [isWhole], as large as the page.
     *
     * The page in a layer of its own changes before the window draws the flight, so the old one's picture is put over it
     * first.
     */
    fun handOver(picture: Bitmap?, isWhole: Boolean, open: () -> Unit) {
        var isOver = false
        val hand = hand@{
            if (isOver) return@hand
            isOver = true
            val last = turn
            preview = Preview(picture, isWhole)
            try {
                open()
            } finally {
                preview = null
            }
            // Something has come over the page meanwhile, so nothing flies.
            if (turn == last) stage.coverAlpha = 0f
        }
        val tab = window.tab
        if (tab == null || !window.showsWebPage || window.workspace.engine.layer == null) return hand()
        val size = stage.pageSize
        val area = Rect(stage.pageLeft, stage.pageTop, stage.pageLeft + size.width, stage.pageTop + size.height)
        window.workspace.snapshot(tab.id, area, size.width) { old ->
            if (old == null) return@snapshot hand()
            stage.cover(old, window.pageColor(tab, tab.id))
            view.viewTreeObserver.registerFrameCommitCallback { view.post(hand) }
            // A window that is not on the screen draws nothing.
            view.postDelayed(hand, COVER_TIME)
        }
    }

    private fun begin(): Int {
        count++
        window.updateBackdrop()
        return ++turn
    }

    private fun end() {
        count--
        if (count == 0 && !window.panels.isOpen) window.hasLightBase = false
        window.updateBackdrop()
    }

    /**
     * The page is about to open a tab. Its picture drops into the tab stack, turning as it shrinks, faster down than
     * aside; the new page clears out of the dark as it grows to the window.
     */
    fun intoStack(picture: Bitmap?) {
        val tab = window.tab ?: return
        val mine = begin()
        val card = PageCard(picture, window.pageColor(tab, tab.id), view.width.toFloat())
        val geometry = window.geometry()
        val from = geometry.full(CardPose())
        val to = CardPose().also { geometry.stack(it, isBack = false) }
        geometry.full(card.pose)
        window.flightCards.show(card)
        window.bar.tabStack.hide(front = true, back = false)
        val down = SpringValue(0f) {}
        down.animateTo(1f, Spring(0.18f), threshold = 0.001f)
        val share = SpringValue(0f) {
            card.pose.blend(from, to, it)
            card.pose.y = lerp(from.y, to.y, down.value)
            window.flightCards.invalidate()
        }
        share.animateTo(1f, Spring(0.25f), threshold = 0.001f) {
            window.flightCards.remove(card)
            window.bar.tabStack.hide(front = false, back = false)
        }
        rise.stop()
        stage.dim = 1f
        val clear = { animate(0.375f, Curves.cubic(0.15f, 0.75f, 0.45f, 1f)) { if (mine == turn) stage.dim = 1 - it } }
        val preview = preview
        stage.coverAlpha = 0f
        if (preview?.picture != null && !preview.isWhole) {
            // The page is laid out anew, so it stays in the dark until the engine shows it.
            whenDrawn(mine) { clear() }
        } else {
            clear()
            preview?.let { uncover(it, mine) }
        }
        growth.snapTo(SMALL)
        // The new page is put in on this pass; it grows from the next.
        view.postOnAnimation { growth.animateTo(1f, Spring(0.42f), threshold = 0.0005f, onEnd = ::end) }
    }

    private fun uncover(preview: Preview, mine: Int) {
        stage.cover(preview.picture, Palette.of(view.context).background)
        whenDrawn(mine) { animate(0.15f, Curves.easeInOut) { if (mine == turn) stage.coverAlpha = 1 - it } }
    }

    /** Calls [action] once the engine shows the new page, or another tab is chosen. */
    private fun whenDrawn(mine: Int, action: () -> Unit) {
        val end = SystemClock.uptimeMillis() + DRAWING_TIME
        var id: String? = null
        fun check() {
            if (mine != turn) return
            val tab = window.tab
            if (id == null) id = tab?.id
            val isOver = tab == null || tab.id != id || SystemClock.uptimeMillis() > end
            if (isOver || window.workspace.engine.hasDrawn(tab.pageId)) action() else view.postOnAnimation(::check)
        }
        // The tab opens on this pass.
        view.postOnAnimation(::check)
    }

    /**
     * A new tab from search: the panel flies up as the window darkens, then the new page slides up into place out of the
     * dark, and the bar comes in after it. [open] makes the tab.
     */
    fun newTab(surface: PanelSurface, onGone: () -> Unit, open: () -> Unit) {
        val mine = begin()
        val state = surface.state
        val old = window.tab?.takeIf { !window.isHome }?.let { tab ->
            PageCard(window.lastPicture(tab), window.pageColor(tab, tab.id), view.width.toFloat())
        }
        old?.let {
            window.cardPose(it.pose, state.card, state.lift)
            window.behind.show(it)
        }
        val shade = window.shade
        shade.alpha = 0f
        shade.visibility = View.VISIBLE
        val isDimmed = stage.dim
        hidesPage = true
        stage.dim = 0f
        stage.coverAlpha = 0f
        rise.stop()
        growth.stop()
        stage.setCard(1f)
        window.motion.show()
        window.motion.entryDrop = window.barHeight.toFloat()
        window.bar.isCovered = false
        window.updateBackdrop()
        open()
        window.render()
        val top = surface.translationY
        animate(0.24f, Curves.easeOut, onEnd = onGone) { surface.translationY = top - view.dp(400f) * it }
        animate(0.12f, Curves.easeIn, delay = 0.1f) { surface.alpha = 1 - it }
        animate(0.17f, Curves.easeOut, onEnd = {
            comeUp(mine) {
                old?.let(window.behind::remove)
                shade.visibility = View.GONE
                end()
            }
        }) { shade.alpha = lerp(isDimmed, 0.7f, it) }
    }

    private fun comeUp(mine: Int, onEnd: () -> Unit) {
        hidesPage = false
        window.updateBackdrop()
        stage.dim = 0.55f
        rise.snapTo(view.dp(106f))
        rise.animateTo(0f, Spring(0.7f), velocity = -view.dp(1200f), onEnd = onEnd)
        animate(0.35f, Curves.easeOut) { if (mine == turn) stage.dim = 0.55f * (1 - it) }
        animate(0.1f, Curves.easeOut, delay = 0.53f) {
            if (mine == turn) window.motion.entryDrop = window.barHeight * (1 - it)
        }
    }

    private companion object {
        /** The longest a page may take to draw before it shows as it is, in milliseconds. */
        const val DRAWING_TIME = 1000L

        /** The longest the old page's picture may take to cover it. */
        const val COVER_TIME = 100L

        /** What a page that opened over another one grows from. */
        const val SMALL = 0.78f
    }
}
