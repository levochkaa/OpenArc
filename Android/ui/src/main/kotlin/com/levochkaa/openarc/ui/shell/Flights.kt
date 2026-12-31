package com.levochkaa.openarc.ui.shell

import android.graphics.Bitmap
import android.view.View
import com.levochkaa.openarc.ui.kit.Curves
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
        stage.dim = 1f
        animate(0.375f, Curves.cubic(0.15f, 0.75f, 0.45f, 1f)) { if (mine == turn) stage.dim = 1 - it }
        rise.stop()
        growth.snapTo(SMALL)
        // The new page is put in on this pass; it grows from the next.
        view.postOnAnimation { growth.animateTo(1f, Spring(0.42f), threshold = 0.0005f, onEnd = ::end) }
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
        /** What a page that opened over another one grows from. */
        const val SMALL = 0.78f
    }
}
