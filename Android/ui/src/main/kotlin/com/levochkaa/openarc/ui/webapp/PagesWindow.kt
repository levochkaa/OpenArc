package com.levochkaa.openarc.ui.webapp

import android.graphics.RectF
import android.os.Build
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.enableEdgeToEdge
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.core.view.isVisible
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.webapp.SitePages
import com.levochkaa.openarc.engine.PageHit
import com.levochkaa.openarc.engine.PageScroll
import com.levochkaa.openarc.engine.isDark
import com.levochkaa.openarc.ui.Messages
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Services
import com.levochkaa.openarc.ui.ToastAction
import com.levochkaa.openarc.ui.kit.Haptics
import com.levochkaa.openarc.ui.kit.MenuItem
import com.levochkaa.openarc.ui.kit.Menus
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.WindowView
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.isNight
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.shell.DownloadQuestion
import com.levochkaa.openarc.ui.shell.PageMenus
import com.levochkaa.openarc.ui.shell.PageStage
import com.levochkaa.openarc.ui.shell.Prompts
import com.levochkaa.openarc.ui.shell.PullToRefresh
import com.levochkaa.openarc.ui.shell.ToastView
import com.levochkaa.openarc.ui.shell.askIn
import com.levochkaa.openarc.ui.shell.chooseSites
import com.levochkaa.openarc.ui.system.Clipboard
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

/**
 * A window for [pages] without tabs. What pages ask, a long press, a pull to reload and full screen work in it as in the
 * browser. A kind of window adds what stands around the page, and then calls [start].
 */
abstract class PagesWindow internal constructor(
    protected val activity: ComponentActivity,
    protected val services: Services,
    private val pages: SitePages,
    protected val openInBrowser: (url: String) -> Unit,
) : Messages {
    protected val engine = pages.engine
    val view: WindowView
    internal val stage: PageStage
    protected var isFullscreen = false
        private set
    private var toast: ToastView? = null

    init {
        activity.enableEdgeToEdge()
        activity.window.isNavigationBarContrastEnforced = false
        // Android 10 tells a window the keyboard's height only in this mode. The window keeps its size all the same.
        @Suppress("DEPRECATION")
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
            activity.window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
        }
        view = WindowView(activity)
        stage = PageStage(activity, engine.view)
        view.pageLayer = engine.layer
        view.content.addView(stage, frame())
    }

    protected fun start() {
        Prompts(activity, pages)
        services.downloads.askIn(activity.lifecycle, DownloadQuestion(activity, services.settings, this))
        val refresh = PullToRefresh(stage.refresh, engine::setPullOffset, pages::reload)
        pages.listener = object : SitePages.Listener {
            override fun onOpenInBrowser(url: String) = openInBrowser(url)

            override fun onWindowClosed() = pageClosed()

            override fun onLongPress(hit: PageHit) = showMenu(hit)

            override fun onFullscreen(isFullscreen: Boolean) = setFullscreen(isFullscreen)

            override fun onPull(distance: Float, released: Boolean) =
                refresh.pull(distance, released, pages.top?.state?.backgroundColor?.let(::isDark) ?: activity.isNight)

            override fun onScroll(scroll: PageScroll) = scrolled(scroll)

            override fun onBar(down: Int) = barCarried(down)

            override fun onPasskeyRefused() = explainPasskey()

            override fun onAppLink(app: String, open: () -> Unit) = offerApp(app, open)
        }
        updateBack()
        view.onOverlays = {
            updateIcons()
            overlaysChanged()
        }
        view.onEdges(stage) { place() }
        view.addOnLayoutChangeListener { _, left, _, right, _, oldLeft, _, oldRight, _ ->
            if (right - left != oldRight - oldLeft) engine.chooseSites(activity, services.settings)
        }
        view.themed { update() }
        chooseSystemBars()
        activity.lifecycleScope.launch(Dispatchers.Main) { pages.pages.collect { update() } }
    }

    /** The window goes away for good. */
    protected abstract fun close()

    /** The window's first page closed itself. */
    protected open fun pageClosed() = close()

    /** A question, a menu or the like came over the page or went. */
    protected open fun overlaysChanged() = Unit

    /** Brings the window up to its pages. */
    protected abstract fun update()

    /** The system's bars turn light or dark with what is under them. */
    protected abstract fun updateIcons()

    /** Lays the window out around the system's bars. */
    protected abstract fun place()

    protected open val hidesSystemBars: Boolean get() = isFullscreen

    /** Where a message stands above, in pixels from the window's bottom. */
    protected open val floor: Int get() = view.edges.bars.bottom + activity.dp(24)

    /** Whether Back is the window's. Otherwise it is the system's, which shows where it leads as the person pulls. */
    protected open val takesBack: Boolean get() = true

    protected open fun scrolled(scroll: PageScroll) = Unit

    protected open fun barCarried(down: Int) = Unit

    protected open fun explainPasskey() = Unit

    protected open fun offerApp(app: String, open: () -> Unit) = Unit

    private fun setFullscreen(isOn: Boolean) {
        if (isFullscreen == isOn) return
        isFullscreen = isOn
        view.chrome.isVisible = !isOn
        val flag = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
        if (isOn) activity.window.addFlags(flag) else activity.window.clearFlags(flag)
        chooseSystemBars()
        place()
        updateBack()
    }

    private fun chooseSystemBars() {
        val controller = WindowInsetsControllerCompat(activity.window, view)
        // Only with bars hidden: Android 10 takes it for a full screen by itself.
        controller.systemBarsBehavior =
            if (hidesSystemBars) WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            else WindowInsetsControllerCompat.BEHAVIOR_DEFAULT
        val bars = WindowInsetsCompat.Type.systemBars()
        if (hidesSystemBars) controller.hide(bars) else controller.show(bars)
    }

    private val back = Back()

    protected fun updateBack() {
        val wanted = back.takeIf { takesBack }
        if (view.shellBack !== wanted) view.shellBack = wanted
    }

    /** Back goes through what the page did, then leaves the window open behind the Home Screen. */
    private inner class Back : WindowView.Overlay {
        override val view: View get() = this@PagesWindow.view

        override fun onBack(): Boolean = when {
            isFullscreen -> {
                if (!engine.exitFullscreen()) setFullscreen(false)
                true
            }
            else -> pages.goBack()
        }
    }

    // A long press

    private fun showMenu(hit: PageHit) {
        val items = buildList {
            hit.linkUrl?.let { addLink(it) }
            hit.imageUrl?.let { url ->
                if (isNotEmpty()) add(MenuItem.divider())
                hit.copyImage?.let { add(MenuItem(text(R.string.oa_browser_context_copy_image), "doc.on.doc", onClick = it)) }
                add(MenuItem(text(R.string.oa_downloads_confirm_download), "square.and.arrow.down") {
                    services.downloads.start(url, pages.top?.url, null, false)
                })
            }
        }
        if (items.isEmpty()) return
        Haptics.medium(view)
        val reach = activity.dp(12f)
        Menus.show(activity, RectF(hit.x - reach, hit.y - reach, hit.x + reach, hit.y + reach), items)
    }

    private fun MutableList<MenuItem>.addLink(url: String) {
        add(MenuItem.heading(PageMenus.menuTitle(url)))
        if (PageMenus.isWeb(url)) {
            add(MenuItem(text(R.string.oa_open_link), "arrow.up.right") { pages.load(url) })
            add(MenuItem(text(R.string.oa_browser_web_app_open_in_browser_action), "safari") { openInBrowser(url) })
        }
        addCopyAndShare(url, null)
    }

    internal fun MutableList<MenuItem>.addCopyAndShare(url: String, title: String?) {
        add(MenuItem(text(R.string.oa_copy_link), "link") { Clipboard.copyLink(activity, url, this@PagesWindow) })
        if (PageMenus.isWeb(url)) {
            add(MenuItem(text(R.string.oa_share_link), "square.and.arrow.up") { PageMenus.share(activity, url, title) })
        }
    }

    protected fun text(id: Int) = activity.getString(id)

    override fun toast(text: String, symbol: String?, action: ToastAction?) = show(ToastView(activity, text, symbol, action))

    internal fun show(new: ToastView) {
        toast?.hide()
        toast = new
        view.top.addView(new, frame(WRAP, WRAP, Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL).apply {
            bottomMargin = maxOf(floor, view.edges.keyboard + activity.dp(24))
            leftMargin = activity.dp(16)
            rightMargin = leftMargin
        })
    }
}
