package com.levochkaa.openarc.ui.webapp

import android.app.ActivityManager
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Rect
import android.view.Gravity
import android.view.View
import android.widget.FrameLayout
import android.widget.ImageView
import androidx.activity.ComponentActivity
import androidx.core.net.toUri
import androidx.core.view.isVisible
import com.levochkaa.openarc.data.webapp.WebAppPages
import com.levochkaa.openarc.engine.PageDisplay
import com.levochkaa.openarc.engine.PageInsets
import com.levochkaa.openarc.engine.isDark
import com.levochkaa.openarc.ui.Services
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.kit.checkId
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.hasDarkNavigationIcons
import com.levochkaa.openarc.ui.kit.hasDarkStatusIcons
import com.levochkaa.openarc.ui.kit.isNight
import com.levochkaa.openarc.ui.kit.roundCorners
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.shell.PageMenus
import com.levochkaa.openarc.ui.system.WebAppIcons

/**
 * The window of an installed app: its page from edge to edge and nothing of the browser's, until the page is not the
 * app's own ([SiteBar]). What pages ask, a long press and a pull to reload work as in the browser.
 */
class WebAppWindow(
    activity: ComponentActivity,
    services: Services,
    private val pages: WebAppPages,
    openInBrowser: (url: String) -> Unit,
) : PagesWindow(activity, services, pages, openInBrowser) {
    private val app = pages.app
    private val icon: Bitmap? = WebAppIcons(activity).read(app.id)
    private val bar: SiteBar
    private val splash: View

    init {
        bar = SiteBar(activity, pages::leaveSite, pages::reload) { pages.top?.let { openInBrowser(it.url) } }
        bar.isVisible = false
        splash = splash()
        view.chrome.addView(bar, frame(height = 0))
        view.chrome.addView(splash, frame())
        engine.setBarCollapses(false)
        engine.setMiniPlayerAllowed(true)
        nameTask()
        start()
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

    override fun close() = activity.finishAndRemoveTask()

    private fun endSplash() {
        if (isSplashOver) return
        isSplashOver = true
        animate(0.2f, onEnd = { view.chrome.removeView(splash) }) { splash.alpha = 1 - it }
        updateIcons()
    }

    override fun update() {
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

    override fun updateIcons() {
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

    override fun place() {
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

    override val hidesSystemBars: Boolean get() = isFullscreen || app.display == PageDisplay.FULLSCREEN

    private companion object {
        const val SPLASH_LIMIT = 5_000L
    }
}
