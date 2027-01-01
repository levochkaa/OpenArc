package com.levochkaa.openarc.data.webapp

import com.levochkaa.openarc.data.profile.TabAddress
import com.levochkaa.openarc.engine.PageEngine
import com.levochkaa.openarc.engine.PageState

/** The pages of an installed app's window: the app's own, and over it the ones it opened, a sign-in or a link to another site. */
class WebAppPages(engine: PageEngine, val app: WebApp) : SitePages(engine) {
    /** The address of the app's own page while it was last inside the app. */
    var appUrl: String = app.startUrl
        private set

    /** Opens the app at [url], if that is a page of its own: its window comes back, or a notification leads there. */
    fun open(url: String? = null) {
        val own = url?.takeIf { TabAddress.isWeb(it) && app.contains(it) }
        if (top != null) return own?.let(::show) ?: Unit
        own?.let { appUrl = it }
        start(appUrl)
    }

    /** In the app's own page: what lay over it was about something else. */
    private fun show(url: String) {
        while (hasPopup) closeTop()
        stepsBack = 0
        load(url)
    }

    /** How many more pages [leaveSite] may go back; 0 while nobody is leaving. */
    private var stepsBack = 0
    private var steppedFrom: String? = null

    /** From another site back to the app: through the page's history, so that Back does not lead to that site again. */
    fun leaveSite() {
        if (hasPopup) return closeTop()
        stepsBack = MOST_STEPS
        stepBack()
    }

    private fun stepBack() {
        val page = pages.value.firstOrNull() ?: return
        steppedFrom = page.url
        // A site that sends the person on again would never end.
        if (page.state.canGoBack && --stepsBack > 0) return engine.goBack(page.id)
        stepsBack = 0
        load(appUrl)
    }

    override fun firstChanged(url: String, state: PageState) {
        if (state.error == null && TabAddress.isWeb(url) && app.contains(url)) appUrl = url
        // A page still on its way does not tell yet whether there is one before it.
        if (stepsBack == 0 || state.isLoading || url == steppedFrom) return
        if (app.contains(url)) stepsBack = 0 else stepBack()
    }

    private companion object {
        const val MOST_STEPS = 20
    }
}
