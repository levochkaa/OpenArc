package com.levochkaa.openarc.ui.webapp

import android.graphics.Rect
import android.view.Gravity
import android.view.View
import androidx.activity.ComponentActivity
import androidx.core.view.isVisible
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.webapp.LinkPages
import com.levochkaa.openarc.engine.PageInsets
import com.levochkaa.openarc.engine.PageScroll
import com.levochkaa.openarc.engine.isDark
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Services
import com.levochkaa.openarc.ui.ToastAction
import com.levochkaa.openarc.ui.kit.MenuItem
import com.levochkaa.openarc.ui.kit.Menus
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.hasDarkNavigationIcons
import com.levochkaa.openarc.ui.kit.hasDarkStatusIcons
import com.levochkaa.openarc.ui.kit.isNight
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.search.PageCommands
import com.levochkaa.openarc.ui.shell.BarHost
import com.levochkaa.openarc.ui.shell.BarMotion
import com.levochkaa.openarc.ui.shell.BarView
import com.levochkaa.openarc.ui.shell.FloatingBarLayout
import com.levochkaa.openarc.ui.shell.PageMenus
import com.levochkaa.openarc.ui.shell.ToastView
import com.levochkaa.openarc.ui.shell.isBarDark
import com.levochkaa.openarc.ui.shell.isExploredByTouch
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

/**
 * The window another app opens over itself for a link (a Custom Tab): the page and the browser's floating bar with Close,
 * the site's name and a menu. It always floats, whatever bar the browser has: the person is still in the other app, and
 * this is not their tabs. Close, or Back at the first page, leads to the app.
 */
class LinkWindow(
    activity: ComponentActivity,
    services: Services,
    private val pages: LinkPages,
    openInBrowser: (url: String) -> Unit,
) : PagesWindow(activity, services, pages, openInBrowser) {
    private val bar = LinkBar(activity, view.content)
    private val motion = BarMotion(bar, object : BarHost {
        override val engine get() = this@LinkWindow.engine
        override val stage get() = this@LinkWindow.stage
        override val isBrowsing get() = true
        override val isBarTaken get() = false
        override val showsWebPage get() = stage.showsPage
        override val collapsesBar get() = this@LinkWindow.collapsesBar

        override fun barMoved(height: Int) {
            engine.setInsets(if (isFullscreen) PageInsets() else pageInsets.copy(bottom = height))
            stage.setBarRoom(if (isFullscreen) 0 else height)
        }
    })
    private var barHeight = 0
    private var shownId: String? = null

    init {
        view.chrome.clipChildren = false
        view.chrome.addView(bar, frame(height = 0, gravity = Gravity.BOTTOM))
        bar.onExpand = motion::expand
        bar.close.setOnClickListener { close() }
        bar.more.setOnClickListener { showMenu() }
        bar.address.setOnClickListener { showAddress() }
        bar.themed { bar.refreshTexts() }
        stage.onTouchEnd = motion::touchEnded
        // The small window would take the other app's task apart.
        engine.setMiniPlayerAllowed(false)
        start()
        val scope = activity.lifecycleScope
        scope.launch(Dispatchers.Main) { services.sites.bars.collect { engine.setBarCollapses(collapsesBar) } }
        scope.launch(Dispatchers.Main) { services.settings.hidesBottomBar.flow.collect { place() } }
        scope.launch(Dispatchers.Main) { services.settings.blursUnderBars.flow.collect { bar.edgeBlur.isVisible = it } }
    }

    private val collapsesBar: Boolean
        get() = pages.top?.let { services.sites.collapsesBar(it.url) } == true && !activity.isExploredByTouch

    override fun close() = activity.finish()

    private var isPageGone = false

    /** A link to a file brings no page, only the question whether to download it, which would go with the window. */
    override fun pageClosed() {
        if (pages.top?.state?.title?.isNotEmpty() == true) return close()
        view.postDelayed({
            isPageGone = true
            overlaysChanged()
        }, QUESTION_TIME)
    }

    override fun overlaysChanged() {
        if (isPageGone && !view.hasOverlays) close()
    }

    /** At the first page Back leads to the app. */
    override val takesBack: Boolean get() = isFullscreen || pages.canGoBack

    override fun scrolled(scroll: PageScroll) = motion.scrolled(scroll)

    override fun barCarried(down: Int) = motion.carried(down)

    override fun update() {
        val page = pages.top ?: return
        val state = page.state
        val error = state.error
        stage.showsPage = error == null
        stage.loadError.isVisible = error != null
        error?.let { stage.loadError.setError(it, page.url) }
        if (shownId != page.id) {
            shownId = page.id
            motion.reset()
        } else if (error != null) motion.show()
        engine.setBarCollapses(collapsesBar)
        bar.setAddress(PageCommands.displayAddress(page.url), error == null && page.url.startsWith("http://", ignoreCase = true))
        bar.loadingLine.update(page.id, state.isLoading, state.progress)
        bar.setDark(if (error == null) state.isBarDark() ?: activity.isNight else activity.isNight)
        val status = statusColor
        stage.setColors(status, state.backgroundColor ?: status)
        placeEdge()
        updateIcons()
        updateBack()
    }

    private val statusColor: Int
        get() = pages.top?.state?.statusColor ?: if (activity.isNight) android.graphics.Color.BLACK else android.graphics.Color.WHITE

    override fun updateIcons() {
        val isTopDark = if (stage.showsPage) isDark(statusColor) else activity.isNight
        activity.window.hasDarkStatusIcons = view.hasDarkIcons ?: !isTopDark
        activity.window.hasDarkNavigationIcons = view.hasDarkBottomIcons ?: !bar.isDark
    }

    private val pageInsets: PageInsets get() = view.edges.bars.run { PageInsets(left, top, right, 0) }

    override fun place() {
        val edges = view.edges
        val bars = edges.bars
        val density = view.resources.displayMetrics.density
        val bottom = bars.bottom / density
        val open = FloatingBarLayout.height(bottom, edges.gestures.bottom / density)
        val vanishes = services.settings.hidesBottomBar.value && !BarView.hasButtons(bottom)
        val strip = if (vanishes) 0f else FloatingBarLayout.collapsedHeight(bottom)
        val height = (open * density).roundToInt()
        val collapsed = (strip * density).roundToInt()
        if (height != barHeight) {
            barHeight = height
            bar.layoutParams = frame(height = height, gravity = Gravity.BOTTOM)
        }
        bar.sideInsets = bars.left to bars.right
        bar.hinge = edges.spine?.run { left..right }
        bar.setRoom(bottom, (height - collapsed) / density, vanishes)
        val page = if (isFullscreen) PageInsets() else pageInsets
        engine.setInsetRange(page.copy(bottom = collapsed), page.copy(bottom = height))
        motion.setHeights(height, collapsed)
        placeEdge()
        stage.setInsets(page.left, page.top, page.right, Rect(bars.left, bars.top, view.width - edges.columnEnd(view.width), height))
        updateIcons()
    }

    /** What ends above the bar goes on under it. */
    private fun placeEdge() = stage.setFloor(pages.top?.state?.edgeColor?.takeIf { engine.movesBar }, barHeight, movesWithBar = true)

    override val floor: Int get() = barHeight + activity.dp(12)

    private fun showMenu() {
        val page = pages.top ?: return
        val items = buildList {
            if (PageMenus.isWeb(page.url)) add(MenuItem(text(R.string.oa_browser_web_app_open_in_browser_action), "safari") {
                openInBrowser(page.url)
                close()
            })
            add(
                if (page.state.isLoading) MenuItem(text(R.string.oa_stop_loading), "xmark", onClick = pages::reloadOrStop)
                else MenuItem(text(R.string.oa_reload), "arrow.clockwise", onClick = pages::reloadOrStop),
            )
            addCopyAndShare(page.url, page.state.title)
        }
        Menus.show(bar.more, items, isDark = bar.isDark)
    }

    /** The name is only the site's; here is the whole address. */
    private fun showAddress() {
        val page = pages.top ?: return
        Menus.show(bar.address, buildList {
            add(MenuItem.heading(PageMenus.menuTitle(page.url)))
            addCopyAndShare(page.url, page.state.title)
        }, lifts = true, isDark = bar.isDark)
    }

    override fun explainPasskey() {
        val text = text(R.string.oa_your_password_manager_offered_no_passkey_it_may_not_know_openarc_yet_sig)
        show(ToastView(activity, text, "lock.fill", action = null, stay = 9_000))
    }

    override fun offerApp(app: String, open: () -> Unit) =
        toast(activity.getString(R.string.oa_open_this_page_in_arg, app), "arrow.up.forward.app.fill", ToastAction(text(R.string.oa_open), run = open))

    private companion object {
        /** An empty page closes a little before its file's question comes. */
        const val QUESTION_TIME = 700L
    }
}
