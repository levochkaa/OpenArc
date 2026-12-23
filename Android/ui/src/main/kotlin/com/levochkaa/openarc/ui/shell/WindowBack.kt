package com.levochkaa.openarc.ui.shell

import android.view.View
import com.levochkaa.openarc.ui.kit.Motion
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.WindowView
import com.levochkaa.openarc.ui.kit.dp

/**
 * The system's Back with no sheet open. It closes what stands over the page, the reader too, then goes back in the page's
 * history, then closes a tab a page or another app opened, and then leaves the app.
 */
internal class WindowBack(private val window: BrowserWindow) : WindowView.Overlay {
    override val view: View get() = window.view

    private val workspace get() = window.workspace
    private val canGoBack get() = window.tab?.page?.canGoBack == true
    private val isReading get() = window.tab?.page?.isReading == true

    /** How far the page gives while the person pulls. */
    private val pull = SpringValue(0f) { share ->
        val scale = 1 - 0.06f * share
        if (!window.panels.isOpen && !window.flights.isActive) window.stage.setCard(scale, radius = view.dp(28f) * minOf(share * 4, 1f))
    }
    private var isPulling = false

    /** Back tells that the finger let go before it tells that it went through. */
    private val letGo = Runnable {
        window.switching.setBackProgress(null)
        window.swipes.cancelBack()
        release()
    }

    private fun release() {
        if (!isPulling) return
        isPulling = false
        pull.animateTo(0f, Spring(0.3f), threshold = 0.001f, onEnd = window::updateBackdrop)
    }

    override fun onBackProgress(progress: Float?) {
        view.removeCallbacks(letGo)
        if (progress == null) {
            view.post(letGo)
            return
        }
        if (!Motion.isOn) return
        if (window.mode == BrowserWindow.Mode.SWITCHER) return window.switching.setBackProgress(progress)
        if (window.hasSomethingOpen || !window.canAct && !window.swipes.isActive) return
        val tab = window.tab ?: return
        if (canGoBack || isReading) {
            isPulling = true
            pull.snapTo(progress)
        } else if (tab.id in window.popups) {
            window.swipes.back(progress)
        }
    }

    override fun onBack(): Boolean {
        view.removeCallbacks(letGo)
        release()
        if (window.closeTopmost()) return true
        val tab = window.tab ?: return false
        when {
            isReading -> workspace.engine.setReading(tab.pageId, false)
            canGoBack -> workspace.goBack()
            tab.id in window.popups -> window.swipes.commitBack()
            tab.id in window.fromApps -> {
                // The other app is what Back leads to.
                workspace.closeTab(tab.id)
                return false
            }
            else -> return false
        }
        return true
    }

    /** With nothing to go back to, Android shows its own way to the home screen. */
    fun update() {
        val tab = window.tab
        val leavesApp = window.opensHome && !window.hasSomethingOpen && !canGoBack && !isReading &&
            (tab == null || tab.id !in window.popups && tab.id !in window.fromApps)
        val wanted = if (leavesApp) null else this
        if (window.view.shellBack !== wanted) window.view.shellBack = wanted
    }
}
