package com.levochkaa.openarc.ui.webapp

import android.app.ActivityManager
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Rect
import android.graphics.RectF
import android.os.Build
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.ImageView
import androidx.activity.ComponentActivity
import androidx.activity.enableEdgeToEdge
import androidx.core.net.toUri
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.core.view.isVisible
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.webapp.WebAppPages
import com.levochkaa.openarc.engine.PageDisplay
import com.levochkaa.openarc.engine.PageHit
import com.levochkaa.openarc.engine.PageInsets
import com.levochkaa.openarc.ui.Messages
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Services
import com.levochkaa.openarc.ui.ToastAction
import com.levochkaa.openarc.ui.kit.Haptics
import com.levochkaa.openarc.ui.kit.MenuItem
import com.levochkaa.openarc.ui.kit.Menus
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.WindowView
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.kit.checkId
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.hasDarkNavigationIcons
import com.levochkaa.openarc.ui.kit.hasDarkStatusIcons
import com.levochkaa.openarc.ui.kit.isNight
import com.levochkaa.openarc.ui.kit.roundCorners
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.shell.DownloadQuestion
import com.levochkaa.openarc.ui.shell.PageMenus
import com.levochkaa.openarc.ui.shell.PageStage
import com.levochkaa.openarc.ui.shell.Prompts
import com.levochkaa.openarc.ui.shell.PullToRefresh
import com.levochkaa.openarc.ui.shell.ToastView
import com.levochkaa.openarc.ui.shell.askIn
import com.levochkaa.openarc.ui.shell.chooseSites
import com.levochkaa.openarc.ui.shell.isDark
import com.levochkaa.openarc.ui.system.Clipboard
import com.levochkaa.openarc.ui.system.WebAppIcons
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

/**
 * The window of an installed app: its page from edge to edge and nothing of the browser's, until the page is not the
 * app's own ([SiteBar]). What pages ask, a long press and a pull to reload work as in the browser.
 */
class WebAppWindow(
    private val activity: ComponentActivity,
    private val services: Services,
    private val pages: WebAppPages,
    private val openInBrowser: (url: String) -> Unit,
) : Messages {
    private val app = pages.app
    private val engine = pages.engine
    private val icon: Bitmap? = WebAppIcons(activity).read(app.id)

    val view: WindowView
    private val stage: PageStage
    private val bar: SiteBar
    private val splash: View
    private var isFullscreen = false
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
        bar = SiteBar(activity, pages::leaveSite, pages::reload) { pages.top?.let { openInBrowser(it.url) } }
        bar.isVisible = false
        splash = splash()
        view.content.addView(stage, frame())
        view.chrome.addView(bar, frame(height = 0))
        view.chrome.addView(splash, frame())
        Prompts(activity, pages)
        services.downloads.askIn(activity.lifecycle, DownloadQuestion(activity, services.settings, this))
        val refresh = PullToRefresh(stage.refresh, engine::setPullOffset, pages::reload)
        pages.listener = object : WebAppPages.Listener {
            override fun onOpenInBrowser(url: String) = openInBrowser(url)

            override fun onAppClosed() = activity.finishAndRemoveTask()

            override fun onLongPress(hit: PageHit) = showMenu(hit)

            override fun onFullscreen(isFullscreen: Boolean) = setFullscreen(isFullscreen)

            override fun onPull(distance: Float, released: Boolean) =
                refresh.pull(distance, released, pages.top?.state?.backgroundColor?.let(::isDark) ?: activity.isNight)
        }
        view.shellBack = Back()
        view.onOverlays = ::updateIcons
        view.onEdges(stage) { place() }
        view.addOnLayoutChangeListener { _, left, _, right, _, oldLeft, _, oldRight, _ ->
            if (right - left != oldRight - oldLeft) engine.chooseSites(activity, services.settings)
        }
        view.themed { update() }
        engine.setBarCollapses(false)
        engine.setMiniPlayerAllowed(true)
        chooseSystemBars()
        nameTask()
        activity.lifecycleScope.launch(Dispatchers.Main) { pages.pages.collect { update() } }
        // A slow site shows as much as it has.
        view.postDelayed(::endSplash, SPLASH_LIMIT)
    }

    /** The app's card in the list of recent apps has its own name and icon. */
    private fun nameTask() {
        val color = app.themeColor ?: 0
        // The newer way takes no picture but the app's own resources.
        @Suppress("DEPRECATION")
        activity.setTaskDescription(ActivityManager.TaskDescription(app.name, icon, color))
    }

    private fun splash() = FrameLayout(activity).apply {
        checkId = "webApp.splash"
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        themed { setBackgroundColor(ground) }
        val picture = ImageView(activity).apply {
            setImageBitmap(icon)
            roundCorners(dp(22f))
        }
        addView(picture, frame(dp(96), dp(96), Gravity.CENTER))
    }

    /** Behind everything of the app until its page has a say. */
    private val ground: Int get() = app.backgroundColor ?: if (activity.isNight) Color.BLACK else Color.WHITE

    private var isSplashOver = false

    private fun endSplash() {
        if (isSplashOver) return
        isSplashOver = true
        animate(0.2f, onEnd = { view.chrome.removeView(splash) }) { splash.alpha = 1 - it }
        updateIcons()
    }

    private fun update() {
        val page = pages.top ?: return
        val state = page.state
        val error = state.error
        stage.showsPage = error == null
        stage.loadError.isVisible = error != null
        error?.let { stage.loadError.setError(it, page.url) }
        val isElsewhere = !app.contains(page.url)
        val hasBar = isElsewhere || error != null
        if (hasBar) bar.show(state.title, host(page.url), hasClose = isElsewhere || pages.hasPopup)
        if (hasBar != bar.isVisible) {
            bar.isVisible = hasBar
            place()
        }
        val status = statusColor
        stage.setColors(status, state.backgroundColor ?: status)
        updateIcons()
        if (!state.isLoading || state.progress > 0.8f) endSplash()
    }

    /** As the browser has it, but for the color the app was installed with, which stands in for a page that names none. */
    private val statusColor: Int
        get() = pages.top?.state?.run { topColor ?: themeColor ?: app.themeColor ?: backgroundColor } ?: app.themeColor ?: ground

    private fun host(url: String): String {
        val isPlain = url.startsWith("http://", ignoreCase = true)
        val host = PageMenus.menuTitle(url).substringBefore('/').ifEmpty { url.toUri().host.orEmpty() }
        return if (isPlain) "http://$host" else host
    }

    private fun updateIcons() {
        val isNight = activity.isNight
        val state = pages.top?.state
        val showsPage = isSplashOver && state?.error == null
        val isTopDark = when {
            bar.isVisible -> isNight
            !isSplashOver -> isDark(ground)
            else -> isDark(statusColor)
        }
        val isBottomDark = if (showsPage) state?.backgroundColor?.let(::isDark) ?: isNight else if (isSplashOver) isNight else isDark(ground)
        activity.window.hasDarkStatusIcons = view.hasDarkIcons ?: !isTopDark
        activity.window.hasDarkNavigationIcons = view.hasDarkBottomIcons ?: !isBottomDark
    }

    // Layout

    private fun place() {
        val bars = view.edges.bars
        val top = if (bar.isVisible) bars.top + activity.dp(SiteBar.HEIGHT) else bars.top
        bar.setEdges(bars)
        if (bar.layoutParams.height != top) bar.layoutParams = frame(height = top)
        // What a site fixes to the bottom stands over the system's bar, and the page goes on behind that.
        val insets = if (isFullscreen) PageInsets() else PageInsets(bars.left, top, bars.right, bars.bottom)
        engine.setInsetRange(insets, insets)
        engine.setInsets(insets)
        stage.setInsets(insets.left, insets.top, insets.right, Rect(bars.left, top, bars.right, bars.bottom))
    }

    private fun setFullscreen(isOn: Boolean) {
        if (isFullscreen == isOn) return
        isFullscreen = isOn
        view.chrome.isVisible = !isOn
        val flag = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
        if (isOn) activity.window.addFlags(flag) else activity.window.clearFlags(flag)
        chooseSystemBars()
        place()
    }

    private fun chooseSystemBars() {
        val controller = WindowInsetsControllerCompat(activity.window, view)
        val isHidden = isFullscreen || app.display == PageDisplay.FULLSCREEN
        // Only with bars hidden: Android 10 takes it for a full screen by itself.
        controller.systemBarsBehavior =
            if (isHidden) WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            else WindowInsetsControllerCompat.BEHAVIOR_DEFAULT
        val bars = WindowInsetsCompat.Type.systemBars()
        if (isHidden) controller.hide(bars) else controller.show(bars)
    }

    /** Back goes through what the page did, then leaves the app open behind the Home Screen. */
    private inner class Back : WindowView.Overlay {
        override val view: View get() = this@WebAppWindow.view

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
        add(MenuItem(text(R.string.oa_copy_link), "link") { Clipboard.copyLink(activity, url, this@WebAppWindow) })
        if (PageMenus.isWeb(url)) {
            add(MenuItem(text(R.string.oa_share_link), "square.and.arrow.up") { PageMenus.share(activity, url, null) })
        }
    }

    private fun text(id: Int) = activity.getString(id)

    override fun toast(text: String, symbol: String?, action: ToastAction?) {
        toast?.hide()
        val new = ToastView(activity, text, symbol, action)
        toast = new
        view.top.addView(new, frame(WRAP, WRAP, Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL).apply {
            bottomMargin = maxOf(view.edges.bars.bottom, view.edges.keyboard) + activity.dp(24)
            leftMargin = activity.dp(16)
            rightMargin = leftMargin
        })
    }

    private companion object {
        const val SPLASH_LIMIT = 5_000L
    }
}
