package com.levochkaa.openarc.browser

import android.os.Bundle
import android.view.View
import androidx.activity.ComponentActivity
import androidx.lifecycle.lifecycleScope
import com.levochkaa.openarc.data.webapp.LinkPages
import com.levochkaa.openarc.ui.settings.AppLanguage
import com.levochkaa.openarc.ui.webapp.LinkWindow
import kotlinx.coroutines.launch

/**
 * The window another app opens over itself for a link, in the browser's process: it has the browser's cookies, blocking
 * and extensions, and is none of its tabs. Its activity is the engine's own kind and passes its events on.
 */
class LinkSession private constructor(private val activity: ComponentActivity, private val process: BrowserProcess) {
    private val engine = process.services.engine.createPageEngine(activity)
    private val pages = LinkPages(engine)
    private val window = LinkWindow(activity, process.services, pages, ::openInBrowser)

    /** Fills the activity. */
    val view: View get() = window.view

    private fun start(savedInstanceState: Bundle?) {
        engine.setClient(LinkRequest.client(activity.intent))
        val url = savedInstanceState?.getString(PAGE) ?: activity.intent.dataString ?: return activity.finish()
        activity.lifecycleScope.launch {
            process.services.privacy.awaitPrivateSites()
            if (!process.services.privacy.opensPrivately(url)) return@launch pages.open(url)
            // Only the browser has private tabs.
            openInBrowser(url)
            activity.finish()
        }
    }

    private fun openInBrowser(url: String) = SiteWindows(activity).openTab(url)

    fun onSaveInstanceState(outState: Bundle) = outState.putString(PAGE, pages.pages.value.firstOrNull()?.url)

    fun onDestroy() = pages.shutdown()

    /** Before the activity passes the change on. */
    fun onConfigurationChanged() {
        AppLanguage.apply(activity, process.services.settings)
        // The activity stays, so its theme must read the new night mode itself.
        activity.theme.rebase()
    }

    companion object {
        private const val PAGE = "LinkSession.page"

        fun create(activity: ComponentActivity, process: BrowserProcess, savedInstanceState: Bundle?): LinkSession {
            AppLanguage.apply(activity, process.services.settings)
            return LinkSession(activity, process).apply { start(savedInstanceState) }
        }
    }
}
