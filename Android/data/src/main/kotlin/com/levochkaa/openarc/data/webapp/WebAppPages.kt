package com.levochkaa.openarc.data.webapp

import com.levochkaa.openarc.data.PageRequests
import com.levochkaa.openarc.data.profile.TabAddress
import com.levochkaa.openarc.engine.PageAuthentication
import com.levochkaa.openarc.engine.PageAuthenticationResponse
import com.levochkaa.openarc.engine.PageDialog
import com.levochkaa.openarc.engine.PageDialogResponse
import com.levochkaa.openarc.engine.PageEngine
import com.levochkaa.openarc.engine.PageHit
import com.levochkaa.openarc.engine.PagePermission
import com.levochkaa.openarc.engine.PagePermissionRequest
import com.levochkaa.openarc.engine.PageScroll
import com.levochkaa.openarc.engine.PageState
import java.util.UUID
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * The pages of an installed app's window: the app's own, and over it the ones it opened, a sign-in or a link to another
 * site. None of them is a tab: they are in no list, no archive and no sync. Main thread only.
 */
class WebAppPages(override val engine: PageEngine, val app: WebApp) : PageRequests {
    data class Page(val id: String, val state: PageState) {
        val url: String get() = state.url.orEmpty()
    }

    /** What the window does about its pages. */
    interface Listener {
        /** Another window of the browser is the place for [url]. */
        fun onOpenInBrowser(url: String)

        /** The app's own page closed itself. */
        fun onAppClosed()

        fun onLongPress(hit: PageHit)

        fun onFullscreen(isFullscreen: Boolean)

        fun onPull(distance: Float, released: Boolean)
    }

    var listener: Listener? = null

    /** The app's page first, the one that shows last. */
    private val shown = MutableStateFlow(emptyList<Page>())
    val pages: StateFlow<List<Page>> = shown.asStateFlow()
    val top: Page? get() = shown.value.lastOrNull()

    /** Whether a page lies over the app's own. */
    val hasPopup: Boolean get() = shown.value.size > 1

    /** The address of the app's own page while it was last inside the app. */
    var appUrl: String = app.startUrl
        private set

    private val shownDialog = MutableStateFlow<PageDialog?>(null)
    private val shownAuthentication = MutableStateFlow<PageAuthentication?>(null)
    private val shownPermission = MutableStateFlow<PagePermissionRequest?>(null)
    private val permissions = mutableListOf<PagePermissionRequest>()
    override val dialog: StateFlow<PageDialog?> = shownDialog.asStateFlow()
    override val authentication: StateFlow<PageAuthentication?> = shownAuthentication.asStateFlow()
    override val permission: StateFlow<PagePermissionRequest?> = shownPermission.asStateFlow()

    init {
        engine.listener = Events()
    }

    /** Opens the app at [url], if that is a page of its own: its window comes back, or a notification leads there. */
    fun open(url: String? = null) {
        val own = url?.takeIf { TabAddress.isWeb(it) && app.contains(it) }
        if (shown.value.isNotEmpty()) return own?.let(::show) ?: Unit
        own?.let { appUrl = it }
        val page = Page(UUID.randomUUID().toString(), PageState(url = appUrl, isLoading = true))
        // Before the call: the engine may answer at once.
        shown.value = listOf(page)
        engine.createPage(page.id, appUrl)
        engine.select(page.id)
    }

    /** In the app's own page: what lay over it was about something else. */
    private fun show(url: String) {
        while (hasPopup) closeTop()
        stepsBack = 0
        load(url)
    }

    fun load(url: String) {
        top?.let { engine.load(it.id, url) }
    }

    fun reload() {
        top?.let { engine.reload(it.id) }
    }

    /** Back in the page that shows, then out of it to the one that opened it. False when only the app's start is left. */
    fun goBack(): Boolean {
        val page = top ?: return false
        when {
            page.state.canGoBack -> engine.goBack(page.id)
            hasPopup -> closeTop()
            else -> return false
        }
        return true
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
        val page = shown.value.firstOrNull() ?: return
        steppedFrom = page.url
        // A site that sends the person on again would never end.
        if (page.state.canGoBack && --stepsBack > 0) return engine.goBack(page.id)
        stepsBack = 0
        load(appUrl)
    }

    private fun closeTop() {
        val page = top ?: return
        remove(page.id)
        engine.close(page.id)
    }

    /** The page below, if any, shows again. */
    private fun remove(id: String) {
        shown.value = shown.value.filter { it.id != id }
        if (shownDialog.value?.pageId == id) shownDialog.value = null
        if (shownAuthentication.value?.pageId == id) shownAuthentication.value = null
        permissions.removeAll { it.pageId == id }
        select()
    }

    private fun select() {
        val id = top?.id
        // The person cannot see who asks anymore.
        shownDialog.value?.takeIf { it.pageId != id }?.let { answer(it.id, PageDialogResponse.Cancel) }
        shownAuthentication.value?.takeIf { it.pageId != id }?.let { answer(it.id, PageAuthenticationResponse.Cancel) }
        engine.select(id)
        showPermission()
    }

    private fun showPermission() {
        shownPermission.value = permissions.firstOrNull { it.pageId == top?.id }
    }

    override fun answer(dialogId: String, response: PageDialogResponse) {
        if (shownDialog.value?.id != dialogId) return
        shownDialog.value = null
        engine.answer(dialogId, response)
    }

    override fun answer(authenticationId: String, response: PageAuthenticationResponse) {
        if (shownAuthentication.value?.id != authenticationId) return
        shownAuthentication.value = null
        engine.answer(authenticationId, response)
    }

    override fun answerPermission(requestId: String, granted: Set<PagePermission>, remember: Boolean) {
        if (!permissions.removeAll { it.id == requestId }) return
        showPermission()
        engine.answerPermission(requestId, granted, remember)
    }

    fun shutdown() {
        listener = null
        engine.listener = null
        shownDialog.value = null
        shownAuthentication.value = null
        shownPermission.value = null
        engine.shutdown()
    }

    private inner class Events : PageEngine.Listener {
        private fun knows(pageId: String) = shown.value.any { it.id == pageId }

        private fun isFree(pageId: String) =
            pageId == top?.id && shownDialog.value == null && shownAuthentication.value == null

        override fun onState(pageId: String, state: PageState) {
            shown.value = shown.value.map { if (it.id == pageId) it.copy(state = state.copy(url = state.url ?: it.state.url)) else it }
            val url = shown.value.firstOrNull()?.takeIf { it.id == pageId }?.url ?: return
            if (state.error == null && TabAddress.isWeb(url) && app.contains(url)) appUrl = url
            // A page still on its way does not tell yet whether there is one before it.
            if (stepsBack == 0 || state.isLoading || url == steppedFrom) return
            if (app.contains(url)) stepsBack = 0 else stepBack()
        }

        override fun onClosed(pageId: String) {
            if (shown.value.firstOrNull()?.id == pageId) return listener?.onAppClosed() ?: Unit
            if (knows(pageId)) remove(pageId)
        }

        override fun onPopupCreated(pageId: String, url: String?, openerId: String?, inBackground: Boolean) {
            if (knows(pageId)) return
            val address = url ?: BLANK_URL
            val isPlaced = TabAddress.isLoadable(address) && shown.value.isNotEmpty()
            if (!isPlaced || inBackground || engine.isPrivate(pageId)) {
                engine.close(pageId)
                if (TabAddress.isWeb(address)) listener?.onOpenInBrowser(address)
                return
            }
            shown.value += Page(pageId, PageState(url = address, isLoading = true))
            select()
        }

        override fun onDialog(dialog: PageDialog) {
            if (isFree(dialog.pageId)) shownDialog.value = dialog else engine.answer(dialog.id, PageDialogResponse.Cancel)
        }

        override fun onDialogGone(id: String) {
            if (shownDialog.value?.id == id) shownDialog.value = null
        }

        override fun onAuthentication(request: PageAuthentication) {
            if (isFree(request.pageId)) shownAuthentication.value = request
            else engine.answer(request.id, PageAuthenticationResponse.Cancel)
        }

        override fun onAuthenticationGone(id: String) {
            if (shownAuthentication.value?.id == id) shownAuthentication.value = null
        }

        override fun onOpenInNewTab(url: String, inBackground: Boolean, isPrivate: Boolean) {
            listener?.onOpenInBrowser(url)
        }

        /** The window is on its way to the front; the page over the app's own stays. */
        override fun onActivate(pageId: String) = Unit

        override fun onLongPress(hit: PageHit) {
            listener?.onLongPress(hit)
        }

        override fun onPermissionRequest(request: PagePermissionRequest) {
            if (!knows(request.pageId)) return engine.answerPermission(request.id, emptySet(), remember = false)
            permissions += request
            showPermission()
        }

        override fun onPermissionRequestGone(id: String) {
            if (permissions.removeAll { it.id == id }) showPermission()
        }

        override fun onFullscreen(pageId: String, isFullscreen: Boolean) {
            listener?.onFullscreen(isFullscreen)
        }

        override fun onScroll(pageId: String, scroll: PageScroll) = Unit

        override fun onPull(pageId: String, distance: Float, released: Boolean) {
            if (pageId == top?.id) listener?.onPull(distance, released)
        }
    }

    private companion object {
        const val BLANK_URL = "about:blank"
        const val MOST_STEPS = 20
    }
}
