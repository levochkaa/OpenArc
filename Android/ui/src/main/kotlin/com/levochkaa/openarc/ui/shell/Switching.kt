package com.levochkaa.openarc.ui.shell

import android.graphics.Bitmap
import android.view.ViewGroup
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.switcher.TabSwitcher
import com.levochkaa.openarc.ui.system.Review
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Brings the tab switcher in over the page, under the bar, and lends it the page's picture and the bar's stack. */
internal class Switching(private val window: BrowserWindow) : SwitcherStage {
    private val bar = window.bar
    private val stack = bar.tabStack
    private var switcher: TabSwitcher? = null

    /** Two fingers on the page brought it in, and they still hold it. */
    private var isPinching = false

    private var review: Job? = null

    val isOpen: Boolean get() = switcher != null

    /** The switcher shows its tabs, on no way in or out. */
    val isSteady: Boolean get() = switcher?.isAnimating == false

    /** On its way to a page that already shows its colors. */
    var landingId: String? = null
        private set

    private fun make(): TabSwitcher? {
        if (switcher != null || window.mode != BrowserWindow.Mode.BROWSING || !window.canAct) return null
        if (!window.workspace.state.value.isReady) return null
        if (window.panels.isOpen) {
            if (window.panels.isUp) return null
            window.panels.closeInstantly()
        }
        window.closeFind()
        window.motion.show()
        window.swipes.uncover(isAnimated = false)
        landingId = null
        val switcher = TabSwitcher(window.activity, window, window.services.thumbnails)
        switcher.stage = this
        this.switcher = switcher
        window.mode = BrowserWindow.Mode.SWITCHER
        window.view.content.addView(switcher, window.view.content.indexOfChild(window.veil), frame())
        return switcher
    }

    fun open() {
        val tab = window.tab
        if (tab == null || window.isHome) return start()
        window.picture(tab) { picture ->
            pagePicture = picture ?: window.lastPicture(tab)
            picture?.let { window.keep(tab, it) }
            start()
        }
    }

    private fun start() {
        val switcher = make() ?: return
        switcher.open()
        window.look.update()
        hidePage()
    }

    /** Once the switcher has drawn over it. */
    private fun hidePage() = window.view.postOnAnimation(window::updateBackdrop)

    fun close() {
        if (switcher?.isAnimating == false) switcher?.close(null)
    }

    fun closeInstantly() {
        switcher?.closeInstantly()
    }

    fun setBackProgress(progress: Float?) {
        switcher?.setBackProgress(progress)
    }

    // Two fingers on the page

    fun beginPinch(x: Float, y: Float): Boolean = hold(x, y, isDrag = false)

    private fun hold(x: Float, y: Float, isDrag: Boolean): Boolean {
        val tab = window.tab?.takeIf { !window.isHome } ?: return false
        pagePicture = window.lastPicture(tab)
        window.picture(tab) { it?.let { picture -> pagePicture = picture } }
        val switcher = make() ?: return false
        isPinching = true
        switcher.beginPinch(x, y, isDrag)
        fadeBar(0f)
        window.look.update()
        hidePage()
        return true
    }

    fun pinch(scale: Float, x: Float, y: Float) {
        if (isPinching) switcher?.pinch(scale, x, y)
    }

    fun endPinch(isCancelled: Boolean) {
        if (!isPinching) return
        isPinching = false
        switcher?.endPinch(isCancelled)
        fadeBar(1f)
    }

    // One finger, up out of the bar's address

    fun beginDrag(x: Float, y: Float): Boolean = hold(x, y, isDrag = true)

    fun drag(x: Float, y: Float) {
        if (isPinching) switcher?.drag(x, y)
    }

    fun endDrag(opens: Boolean) {
        if (!isPinching) return
        isPinching = false
        switcher?.endDrag(opens)
        fadeBar(1f)
    }

    private fun fadeBar(alpha: Float) {
        val from = bar.alpha
        animate(0.12f) { bar.alpha = from + (alpha - from) * it }
    }

    // The stage

    override val flights: ViewGroup get() = window.flightLayer

    override var pagePicture: Bitmap? = null
        private set

    override fun stackCard(slot: Int): StackPose = window.stackCard(slot)

    override fun hideStackCards(front: Boolean, back: Boolean) = stack.hide(front, back)

    override val isBarHidden: Boolean get() = bar.alpha == 0f

    override fun setBarShare(share: Float, keepsMaterial: Boolean) = bar.setSwitcherShare(share, keepsMaterial)

    override fun willLand(tabId: String?) {
        landingId = tabId
        window.updateBackdrop()
        tabId?.let { window.look.match(it, usesPicture = false) }
    }

    /** A pause between closing regular tabs is the moment to ask for a rating; a page or a search never is. */
    override fun didCloseTab(isArchived: Boolean) {
        review?.cancel()
        if (!isArchived) return
        review = window.activity.lifecycleScope.launch {
            delay(2_000)
            val isCalm = isSteady && !window.view.hasOverlays && window.view.hasWindowFocus() && window.tab?.isPrivate == false
            if (isCalm) Review(window.activity, window.services.settings).askIfDue(window.activity)
        }
    }

    override fun didClose() {
        review?.cancel()
        val switcher = switcher ?: return
        this.switcher = null
        isPinching = false
        landingId = null
        pagePicture = null
        bar.alpha = 1f
        window.mode = BrowserWindow.Mode.BROWSING
        window.view.content.removeView(switcher)
        window.updateBackdrop()
        window.render()
        // The engine shows a page a few frames after it is chosen.
        window.tab?.let { tab ->
            window.lastPicture(tab)?.let { window.swipes.cover(tab.id, PageCard(it, window.pageColor(tab, tab.id), window.view.width.toFloat())) }
        }
        window.look.update()
    }
}
