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
 * The pages of a window without tabs: the one it opened with, and over it the ones that one opened, such as a sign-in.
 * None of them is a tab: they are in no list, no archive and no sync. Main thread only.
 */
abstract class SitePages(final override val engine: PageEngine) : PageRequests {
    data class Page(val id: String, val state: PageState) {
        val url: String get() = state.url.orEmpty()
    }

    /** What the window does about its pages. */
    interface Listener {
        /** Another window of the browser is the place for [url]. */
        fun onOpenInBrowser(url: String)

        /** The window's first page closed itself. */
        fun onWindowClosed()

        fun onLongPress(hit: PageHit)

        fun onFullscreen(isFullscreen: Boolean)

        fun onPull(distance: Float, released: Boolean)

        fun onScroll(scroll: PageScroll) {}

        /** See [PageEngine.Listener.onBar]. */
        fun onBar(down: Int) {}

        /** See [PageEngine.Listener.onPasskeyRefused]. */
        fun onPasskeyRefused() {}

        /** See [PageEngine.Listener.onAppLink]. */
        fun onAppLink(app: String, open: () -> Unit) {}
    }

    var listener: Listener? = null

    /** The window's first page first, the one that shows last. */
    private val shown = MutableStateFlow(emptyList<Page>())
    val pages: StateFlow<List<Page>> = shown.asStateFlow()
    val top: Page? get() = shown.value.lastOrNull()

    /** Whether a page lies over the window's first. */
    val hasPopup: Boolean get() = shown.value.size > 1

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

    /** Opens the window's first page. */
    protected fun start(url: String) {
        val page = Page(UUID.randomUUID().toString(), PageState(url = url, isLoading = true))
        // Before the call: the engine may answer at once.
        shown.value = listOf(page)
        engine.createPage(page.id, url)
        engine.select(page.id)
    }

    /** The window's first page says how it is. */
    protected open fun firstChanged(url: String, state: PageState) = Unit

    fun load(url: String) {
        top?.let { engine.load(it.id, url) }
    }

    fun reload() {
        top?.let { engine.reload(it.id) }
    }

    fun reloadOrStop() {
        top?.let { if (it.state.isLoading) engine.stop(it.id) else engine.reload(it.id) }
    }

    /** Whether [goBack] has somewhere to go. */
    val canGoBack: Boolean get() = hasPopup || top?.state?.canGoBack == true

    /** Back in the page that shows, then out of it to the one that opened it. False when only the window's start is left. */
    fun goBack(): Boolean {
        val page = top ?: return false
        when {
            page.state.canGoBack -> engine.goBack(page.id)
            hasPopup -> closeTop()
            else -> return false
        }
        return true
    }

    protected fun closeTop() {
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
            firstChanged(url, state)
        }

        override fun onClosed(pageId: String) {
            if (shown.value.firstOrNull()?.id == pageId) return listener?.onWindowClosed() ?: Unit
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

        /** The window is on its way to the front; the page over its first stays. */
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

        override fun onScroll(pageId: String, scroll: PageScroll) {
            if (pageId == top?.id) listener?.onScroll(scroll)
        }

        override fun onBar(pageId: String, down: Int) {
            if (pageId == top?.id) listener?.onBar(down)
        }

        override fun onPasskeyRefused(pageId: String) {
            if (pageId == top?.id) listener?.onPasskeyRefused()
        }

        override fun onAppLink(pageId: String, app: String, open: () -> Unit) {
            if (pageId == top?.id) listener?.onAppLink(app, open)
        }

        override fun onPull(pageId: String, distance: Float, released: Boolean) {
            if (pageId == top?.id) listener?.onPull(distance, released)
        }
    }

    private companion object {
        const val BLANK_URL = "about:blank"
    }
}
