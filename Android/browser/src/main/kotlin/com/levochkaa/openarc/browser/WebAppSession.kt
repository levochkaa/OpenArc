package com.levochkaa.openarc.browser

import android.content.Intent
import android.os.Bundle
import android.view.View
import androidx.activity.ComponentActivity
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.webapp.WebApp
import com.levochkaa.openarc.data.webapp.WebAppPages
import com.levochkaa.openarc.ui.settings.AppLanguage
import com.levochkaa.openarc.ui.webapp.WebAppWindow
import kotlinx.coroutines.launch

/**
 * The window of one installed app, in the browser's process: it has the browser's cookies, blocking and extensions, and
 * none of its tabs. Its activity is the engine's own kind and passes its events on.
 */
class WebAppSession private constructor(private val activity: ComponentActivity, private val process: BrowserProcess, app: WebApp) {
    private val pages = WebAppPages(process.services.engine.createPageEngine(activity), app)
    private val window = WebAppWindow(activity, process.services, pages, ::openInBrowser)

    /** Fills the activity. */
    val view: View get() = window.view

    private fun start(savedInstanceState: Bundle?) {
        activity.lifecycleScope.launch {
            process.services.privacy.awaitPrivateSites()
            pages.open(asked ?: savedInstanceState?.getString(PAGE) ?: WebApp.page(activity.intent))
            isOpen = true
        }
    }

    private var isOpen = false

    /** The page a notification asked for while the window was still being made. */
    private var asked: String? = null

    /** The shortcut only brings the window to the front, and the app stays where it was. */
    fun onNewIntent(intent: Intent) {
        val page = WebApp.page(intent) ?: return
        if (isOpen) pages.open(page) else asked = page
    }

    private fun openInBrowser(url: String) = SiteWindows(activity).openTab(url)

    fun onSaveInstanceState(outState: Bundle) = outState.putString(PAGE, pages.appUrl)

    fun onDestroy() = pages.shutdown()

    /** Before the activity passes the change on. */
    fun onConfigurationChanged() {
        AppLanguage.apply(activity, process.services.settings)
        // The activity stays, so its theme must read the new night mode itself.
        activity.theme.rebase()
    }

    companion object {
        private const val PAGE = "WebAppSession.page"

        /** The app [activity] was started for. Without one it has nothing to show, and has finished. */
        fun app(activity: ComponentActivity): WebApp? = WebApp.from(activity.intent).also { if (it == null) activity.finishAndRemoveTask() }

        fun create(activity: ComponentActivity, process: BrowserProcess, app: WebApp, savedInstanceState: Bundle?): WebAppSession {
            AppLanguage.apply(activity, process.services.settings)
            return WebAppSession(activity, process, app).apply { start(savedInstanceState) }
        }
    }
}
