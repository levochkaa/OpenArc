package com.levochkaa.openarc.engine.chromium

import com.levochkaa.openarc.bridge.PageBridge
import android.content.Intent
import android.graphics.Rect
import android.os.SystemClock
import android.view.ViewTreeObserver
import com.levochkaa.openarc.engine.PageError
import com.levochkaa.openarc.engine.PageHit
import com.levochkaa.openarc.engine.PageScroll
import com.levochkaa.openarc.engine.PageState
import com.levochkaa.openarc.engine.ServerCertificate
import com.levochkaa.openarc.engine.page.LinkChain
import com.levochkaa.openarc.engine.page.OtherApps
import com.levochkaa.openarc.engine.page.displayOrigin
import java.nio.ByteBuffer
import kotlin.math.abs
import kotlin.math.ln
import kotlin.math.roundToInt
import org.chromium.cc.mojom.RootScrollOffsetUpdateFrequency
import org.chromium.chrome.browser.ServiceTabLauncher
import org.chromium.chrome.browser.desktop_site.DesktopSiteUtils
import org.chromium.chrome.browser.pdf.PdfPage
import org.chromium.chrome.browser.pdf.PdfUtils
import org.chromium.chrome.browser.profiles.Profile
import org.chromium.chrome.browser.tab.Tab
import org.chromium.chrome.browser.tab.TabLaunchType
import org.chromium.chrome.browser.tab.TabObserver
import org.chromium.chrome.browser.tab.TabState
import org.chromium.chrome.browser.tab.TabStateExtractor
import org.chromium.chrome.browser.tab.TabUserAgent
import org.chromium.chrome.browser.tab.TabUtils
import org.chromium.chrome.browser.tab.WebContentsState
import org.chromium.chrome.browser.tabmodel.ChromeTabCreator
import org.chromium.chrome.browser.tabmodel.TabCreator
import org.chromium.chrome.browser.tabmodel.TabList
import org.chromium.components.embedder_support.contextmenu.ContextMenuParams
import org.chromium.components.embedder_support.util.UrlConstants
import org.chromium.components.find_in_page.FindInPageBridge
import org.chromium.components.find_in_page.FindNotificationDetails
import org.chromium.components.tabs.TabAlert
import org.chromium.content_public.browser.GestureListenerManager
import org.chromium.content_public.browser.GestureStateListener
import org.chromium.content_public.browser.HostZoomMap
import org.chromium.content_public.browser.ImeAdapter
import org.chromium.content_public.browser.ImeEventObserver
import org.chromium.content_public.browser.LoadUrlParams
import org.chromium.content_public.browser.NavigationHandle
import org.chromium.content_public.browser.RenderCoordinates
import org.chromium.content_public.browser.WebContents
import org.chromium.ui.OverscrollAction
import org.chromium.ui.OverscrollRefreshHandler
import org.chromium.ui.base.PageTransition
import org.chromium.url.GURL
import org.chromium.url.Origin
import uniffi.openarc_core.coreSitePermissionOrigin

/** A page and, once it loads something, its tab of Chrome's. */
internal class ChromiumPage(
    private val owner: ChromiumPageEngine,
    val id: String,
    val isPrivate: Boolean,
    url: String?,
    title: String = "",
    private var savedState: ByteArray? = null,
    /** Made by a page or an extension, not by the browser. */
    private val isPopup: Boolean = false,
) {
    var state = PageState(url, title = title)
        private set
    var tab: Tab? = null
        private set
    var textZoom = 1f
        private set
    val prefersDesktop: Boolean
        get() = tab?.let {
            when (it.userAgent) {
                TabUserAgent.DESKTOP -> true
                TabUserAgent.MOBILE -> false
                else -> DesktopSiteUtils.shouldOverrideDesktopSite(it.profile, it.url, owner.activity)
            }
        } ?: owner.engine.isDesktopByDefault

    /** Told to load while Chromium was not running yet. */
    var loadsHidden = false
        private set

    /** Wrong passwords given to a server since the page last changed. */
    val passwordsGiven = HashMap<String, Int>()

    /** The page on screen, while [PageState.url] may already name the one on its way. */
    var documentUrl: String? = null
        private set

    /** What led the page to where it is going. */
    val links = LinkChain()
    private var failedUrl: String? = null
    private var isCrashed = false
    private var lastCrash = 0L
    private var isAsleep = false

    /** Chromium made no tab for it to wait in. */
    private var isStuck = false

    /** When it was last on screen, or made. */
    var lastShown = SystemClock.elapsedRealtime()
        private set
    private var finder: FindInPageBridge? = null
    private var onFound: ((Int, Int, Boolean) -> Unit)? = null
    private var isTouching = false

    /**
     * Chromium zooms with the fingers on the page: the page neither forbids it there nor took their moves itself. It
     * holds until the next touch, as Chromium ends a pinch once the fingers are close.
     */
    var leavesPinch = false
        private set

    fun update(change: PageState.() -> PageState) {
        val next = state.change()
        if (next == state) return
        state = next
        owner.emit(this)
    }

    // Loading

    fun load(url: String) {
        if (OtherApps.matches(url) && OtherApps.scheme(url) !in OWN_SCHEMES) {
            owner.questions.openInOtherApp(id, state.url, url, isUserAction = false)
            return
        }
        failedUrl = null
        links.onLoad()
        passwordsGiven.clear()
        owner.questions.cancel(id)
        isAbandoned = false
        update { copy(url = url, title = if (url == this.url) title else "", isScripted = false, isLoading = true, progress = 0f, error = null) }
        val tab = tab
        if (tab != null) {
            // Before the load, which the site waits for.
            siteRequest(url)?.let { ServiceTabLauncher.onWebContentsForRequestAvailable(it, tab.webContents) }
            tab.loadUrl(LoadUrlParams(chromiumAddress(url)))
        } else if (owner.isStarted) {
            savedState = null
            start()
        } else {
            loadsHidden = true
        }
    }

    /** A private page is no answer for a site's worker, which must not learn of it. */
    private fun siteRequest(url: String): Int? = if (isPrivate) null else owner.engine.takeRequest(url)

    /** Goes where the page itself leads: its address shows once it has loaded, and the site hears who sent the person. */
    fun follow(url: String) {
        val contents = tab?.webContents ?: return load(url)
        isAbandoned = false
        tab?.loadUrl(LoadUrlParams(url, PageTransition.LINK).apply {
            isRendererInitiated = true
            initiatorOrigin = contents.mainFrame?.lastCommittedOrigin ?: Origin.createOpaqueOrigin()
        })
    }

    /** Makes the page's tab, which loads its address or goes back to its saved history, once the blocker has its rules. */
    fun start() = owner.engine.rules.whenReady {
        if (tab == null && owner.page(id) === this) {
            makeTab()
            if (owner.isSelected(this)) owner.show(this)
        }
    }

    private fun makeTab() {
        val url = state.url ?: return
        loadsHidden = false
        val saved = savedState
        savedState = null
        val made = owner.makeTab(this) { creator ->
            (if (saved != null) restore(creator, saved) else null)
                ?: create(creator, url)
        }
        if (made == null) update { copy(isLoading = false, error = PageError(PageError.Kind.OTHER)) }
    }

    private fun create(creator: TabCreator, url: String): Tab? {
        val address = LoadUrlParams(chromiumAddress(url))
        val request = siteRequest(url) ?: return creator.createNewTab(address, TabLaunchType.FROM_LONGPRESS_BACKGROUND, null)
        // Chrome's own creator tells the site of the page when the intent names a request.
        val intent = Intent().putExtra(ServiceTabLauncher.LAUNCH_REQUEST_ID_EXTRA, request)
        return (creator as ChromeTabCreator).createNewTab(address, TabLaunchType.FROM_LONGPRESS_BACKGROUND, null, intent)
    }

    /** Whether the page came from an earlier launch and nobody has looked at it yet: it has no tab. */
    val isWaiting: Boolean
        get() = tab == null && !isPrivate && !isStuck && !owner.isSelected(this) && state.url?.let(::GURL)?.scheme in setOf("http", "https")

    /** Makes the page's tab without loading it. It loads when it shows, as after a sleep. */
    fun wait(profile: Profile) {
        val url = state.url ?: return
        val made = owner.makeTab(this) { creator ->
            savedState?.let { restore(creator, it) }
                ?: WebContentsState.createSingleNavigationWebContentsState(profile, state.title, LoadUrlParams(chromiumAddress(url)))?.let { restore(creator, it) }
        }
        isStuck = made == null
        isAsleep = made != null
        if (made != null) savedState = null
    }

    /** Takes the tab of a link's preview. False when the page has to load. */
    fun adopt(preview: ChromiumLinkPreview): Boolean {
        // Chromium shows the tab as it joins the others.
        isMovingIn = true
        val made = owner.makeTab(this) { preview.join() }
        if (made == null) {
            isMovingIn = false
            return false
        }
        documentUrl = made.url.spec
        update { copy(isLoading = made.isLoading, progress = made.progress) }
        applyTextZoom()
        owner.tools.onDocument(id, isSameAddress = false)
        if (!made.isLoading) owner.tools.onLoaded(id)
        return true
    }

    private fun restore(creator: TabCreator, saved: ByteArray): Tab? {
        val version = saved.firstOrNull()?.toInt() ?: return null
        val buffer = ByteBuffer.allocateDirect(saved.size - 1).put(saved, 1, saved.size - 1)
        return restore(creator, WebContentsState(buffer, version))
    }

    private fun restore(creator: TabCreator, contents: WebContentsState): Tab? {
        val tabState = TabState().apply {
            contentsState = contents.also { it.setFallbackUrlForRestorationFailure(state.url.orEmpty()) }
            isIncognito = false
            timestampMillis = System.currentTimeMillis()
            tabLaunchTypeAtCreation = TabLaunchType.FROM_RESTORE
        }
        return creator.createFrozenTab(tabState, Tab.INVALID_TAB_ID, TabList.INVALID_TAB_INDEX, TabLaunchType.FROM_RESTORE)
    }

    /** One byte names the format, as Chrome's own tab files do. */
    fun saveState(): ByteArray? {
        if (isPrivate) return null
        val tab = tab ?: return savedState
        val contents = TabStateExtractor.getWebContentsState(tab) ?: return null
        val buffer = contents.buffer().duplicate().apply { rewind() }
        return ByteArray(buffer.remaining() + 1).also {
            it[0] = contents.version().toByte()
            buffer.get(it, 1, buffer.remaining())
        }
    }

    /** Leaves the page itself. One not shown yet since the last launch keeps its past as saved. */
    fun clearHistory() {
        savedState = null
        val tab = tab ?: return
        tab.webContents?.navigationController?.clearHistory()
        updateNavigation(tab)
    }

    fun onSeen() {
        lastShown = SystemClock.elapsedRealtime()
    }

    /** Whether the page is live behind others and loads again as it was: a translation, the reader and a script's page would not. */
    val isAwake: Boolean
        get() = !isAsleep && !isCrashed && !owner.isSelected(this) && state.run {
            !isLoading && !isPlayingAudio && !isReading && !isTranslated && !isScripted && error == null
        } && tab?.url?.scheme in setOf("http", "https")

    fun sleep() {
        val contents = tab?.webContents ?: return
        isAsleep = true
        isAsleep = PageBridge.sleep(contents)
    }

    /**
     * A preview's page is in the window, but Chromium shows its bare background until the page has drawn in the new size.
     */
    var isMovingIn = false
        private set

    fun onShown() {
        // The frame it speaks of is with the compositor; the next one on the screen has the page.
        if (isMovingIn) tab?.webContents?.mainFrame?.insertVisualStateCallback {
            owner.view.afterNextFrame { isMovingIn = false }
        }
        if (isCrashed) {
            isCrashed = false
            reload()
        }
    }

    fun reload() {
        val tab = tab ?: return start()
        val url = failedUrl
        // A failed address may never have entered the history.
        if (url != null && tab.url.spec != url) return load(url)
        links.onLoad()
        tab.reload()
    }

    /** The tab's page is ready to be watched, at first and after Chrome replaces its contents. */
    fun attach(tab: Tab) {
        if (this.tab !== tab) {
            this.tab = tab
            tab.addObserver(observer)
        }
        connect(tab)
        updateNavigation(tab)
    }

    val scrollOffset: Int get() = tab?.webContents?.let(RenderCoordinates::fromWebContents)?.scrollYPixInt ?: 0

    /** What the page's contents last heard from [leaveRoom]. */
    private var room = 0

    /** [pixels] at the page's bottom lie under the system's bar: `env(safe-area-inset-bottom)` for a page that asks. */
    fun leaveRoom(pixels: Int) {
        if (room == pixels) return
        val contents = tab?.webContents ?: return
        room = pixels
        val density = owner.activity.resources.displayMetrics.density
        contents.setDisplayCutoutSafeArea(Rect(0, 0, 0, (pixels / density).roundToInt()))
    }

    private fun connect(tab: Tab) {
        val contents = tab.webContents ?: return
        room = 0
        PageBridge.connect(contents, bridgeClient)
        owner.activity.miniPlayer.watch(contents)
        if (owner.isSelected(this)) owner.activity.miniPlayer.show(contents)
        contents.setOverscrollRefreshHandler(pull)
        GestureListenerManager.fromWebContents(contents)?.let {
            it.removeListener(gestures)
            it.addListener(gestures, RootScrollOffsetUpdateFrequency.ALL_UPDATES)
        }
        ImeAdapter.fromWebContents(contents)?.let {
            it.removeEventObserver(fields)
            it.addEventObserver(fields)
        }
    }

    /** Lets go of the tab, which its owner closes. */
    fun detach(): Tab? {
        val tab = tab ?: return null
        stopFinding()
        this.tab = null
        tab.removeObserver(observer)
        return tab
    }

    /** What becomes of an address a page was about to load. */
    enum class Navigation {
        /** The page loads it. */
        LOADS,

        /** The browser deals with it, and the page stays: it may be under a question or load something else next. */
        STAYS,

        /** It opened elsewhere. Chromium closes a tab that was there only to lead to it. */
        LEFT,
    }

    /**
     * What the browser does with this address in place of the page. [isByPage]: not typed or opened by the browser.
     * [isForm]: it takes a form's fields along, which no app would get.
     */
    fun navigation(url: String, isMainFrame: Boolean, hasUserGesture: Boolean, isByPage: Boolean, isForm: Boolean): Navigation {
        if (OtherApps.matches(url) && OtherApps.scheme(url) !in OWN_SCHEMES) {
            val from = when {
                !isByPage -> state.url
                isEmpty -> openerUrl ?: state.url
                else -> documentUrl ?: state.url
            }
            if (if (isMainFrame) links.hasJustLeft else !hasUserGesture) return Navigation.STAYS
            val isByPerson = !isPrivate && if (isMainFrame) links.isByPerson else isByPage
            if (!owner.questions.openInOtherApp(id, from, url, hasUserGesture, isByPerson)) return Navigation.STAYS
            links.onLeft()
            return Navigation.LEFT
        }
        if (!isMainFrame) return Navigation.LOADS
        if (OtherApps.scheme(url) == "ftp") {
            // Chromium dropped it and would leave the link without a word.
            owner.view.post { update { copy(error = PageError(PageError.Kind.UNSUPPORTED)) } }
            return Navigation.STAYS
        }
        if (!isPrivate && owner.engine.opensPrivately(url)) {
            owner.view.post { owner.listener?.onOpenInNewTab(url, inBackground = false, isPrivate = true) }
            return Navigation.LEFT
        }
        if (!isPrivate && !isForm &&
            owner.questions.openLinkInApp(id, documentUrl ?: openerUrl, url, links.isByPerson, isMainFrame = true, links.sent)
        ) {
            links.onLeft()
            return Navigation.LEFT
        }
        owner.questions.cancel(id, keepsOpenApp = true)
        return Navigation.LOADS
    }

    /** Chrome opens a PDF of this phone under an address of its viewer's; [address] is the way back. */
    private fun chromiumAddress(url: String): String = PdfUtils.getEncodedContentUri(url, owner.activity) ?: url

    // What the browser sets

    val isZoomedIn: Boolean
        get() = pdf != null || tab?.webContents?.isZoomedIn == true

    /** The viewer in place of the page when the address is a PDF file. */
    val pdf: PdfPage?
        get() = tab?.nativePage as? PdfPage

    /** Nothing has loaded in its tab yet. */
    val isEmpty: Boolean
        get() = tab?.webContents?.navigationController?.isInitialNavigation == true

    /** Its address went to another app or nowhere, and no other has come since. */
    var isAbandoned = false

    /** The page whose link opened this one. A question asked before anything has loaded is that page's. */
    var openerUrl: String? = null

    fun findInPdf(isFinding: Boolean) {
        val pdf = pdf ?: return
        if (!isFinding) return pdf.closeFindInPage()
        if (!pdf.findInPage()) return
        update { copy(isFindingInPdf = true) }
        // Its own button closes it too, and nothing tells of that.
        val layouts = owner.view
        layouts.viewTreeObserver.addOnGlobalLayoutListener(object : ViewTreeObserver.OnGlobalLayoutListener {
            override fun onGlobalLayout() {
                if (this@ChromiumPage.pdf === pdf && pdf.isFindInPageShown) return
                layouts.viewTreeObserver.removeOnGlobalLayoutListener(this)
                update { copy(isFindingInPdf = false) }
            }
        })
    }

    fun setTextZoom(zoom: Float) {
        textZoom = zoom
        applyTextZoom()
    }

    /** Chromium keeps a zoom for each site; a tab brings its own along to every site it opens. */
    private fun applyTextZoom() {
        val contents = tab?.webContents ?: return
        val level = ln(textZoom.toDouble()) / ln(ZOOM_STEP)
        if (abs(HostZoomMap.getZoomLevel(contents) - level) > 0.01) HostZoomMap.setZoomLevel(contents, level)
    }

    fun setPrefersDesktop(prefersDesktop: Boolean) {
        if (this.prefersDesktop == prefersDesktop) return
        val tab = tab ?: return
        // Chrome keeps the choice for the site, in every tab. desktop-site-per-tab.patch makes it hold for this one.
        tab.userAgent = if (prefersDesktop) TabUserAgent.DESKTOP else TabUserAgent.MOBILE
        TabUtils.switchUserAgent(tab, prefersDesktop)
    }

    fun evaluate(script: String, onResult: (String?) -> Unit) {
        val contents = tab?.webContents ?: return onResult(null)
        PageBridge.evaluate(contents, script, onResult)
    }

    // Find on Page

    private var query = ""

    fun find(query: String, onResult: (Int, Int, Boolean) -> Unit) {
        val contents = tab?.webContents ?: return onResult(0, 0, true)
        val finder = finder ?: FindInPageBridge(contents).also { finder = it }
        this.query = query
        onFound = onResult
        if (query.isEmpty()) {
            finder.stopFinding(true)
            onResult(0, 0, true)
        } else {
            finder.startFinding(query, true, false)
        }
    }

    fun findNext(forward: Boolean) {
        if (query.isNotEmpty()) finder?.startFinding(query, forward, false)
    }

    fun stopFinding() {
        onFound = null
        finder?.let {
            it.stopFinding(true)
            it.destroy()
        }
        finder = null
    }

    fun onLongPress(params: ContextMenuParams) {
        val density = owner.activity.resources.displayMetrics.density
        // The menu opens a link for the browser, not for the page, which would let a site into pages an extension keeps
        // to itself.
        val isKept = params.linkUrl.scheme == "chrome-extension" && params.pageUrl.scheme != "chrome-extension"
        val hit = PageHit(
            id,
            linkUrl = params.linkUrl.spec.ifEmpty { null }.takeIf { params.isAnchor && !isKept },
            linkText = params.linkText.trim().ifEmpty { null },
            imageUrl = params.srcUrl.spec.ifEmpty { null }.takeIf { params.isImage },
            videoUrl = params.srcUrl.spec.ifEmpty { null }.takeIf { params.isVideo },
            x = (params.triggeringTouchXDp * density).roundToInt() + owner.view.pageLeft,
            y = (params.triggeringTouchYDp * density).roundToInt() + owner.view.pageTop,
            copyImage = tab?.webContents?.takeIf { params.isImage }?.let { contents ->
                { PageBridge.copyImage(contents, params.triggeringTouchXDp, params.triggeringTouchYDp) }
            },
        )
        if (hit.linkUrl != null || hit.imageUrl != null || hit.videoUrl != null) owner.listener?.onLongPress(hit)
    }

    // What Chromium reports

    private val bridgeClient = object : PageBridge.Client {
        override fun onMessage(message: String) {
            // The empty document under a PDF, which nobody sees.
            if (pdf != null) return
            // Chromium hears more than the script does: sound a page makes without an element.
            if (!message.startsWith("{\"playing\"")) owner.tools.onMessage(id, message)
        }

        override fun onDocument(url: String, pageUrl: String, isMainFrame: Boolean): String? =
            owner.engine.rules.hidingScript(url, pageUrl, isMainFrame)

        override fun onPinch() {
            leavesPinch = true
        }
    }

    private fun updateNavigation(tab: Tab) = update {
        val url = failedUrl ?: address(tab.url.spec) ?: if (isPopup) BLANK else this.url
        val page = if (pdf == null) this else copy(themeColor = null, backgroundColor = null, topColor = null, bottomColor = null, forbidsZoom = false)
        page.copy(
            url = url,
            isScripted = url == BLANK && (isPopup || documentUrl == BLANK),
            title = when {
                error != null -> ""
                // A file is known by its name, which its address has too.
                pdf != null -> tab.title
                else -> tab.title.takeUnless { it.isNotEmpty() && it in tab.url.spec }.orEmpty()
            },
            isPdf = pdf != null,
            canFindInPdf = !PdfViewer.isUsed,
            canGoBack = tab.canGoBack(),
            canGoForward = tab.canGoForward(),
        )
    }

    /** Safe Browsing's warning is a page of its own with a way back. Chromium knows of it once all were told of the error. */
    private fun showWarning(url: String) {
        val webContents = tab?.webContents ?: return
        if (failedUrl != url || state.error == null || !PageBridge.showsWarning(webContents)) return
        update { copy(error = null) }
        // Its colors for the bars.
        owner.tools.onDocument(id, isSameAddress = false)
    }

    /** Once all were told of the error: a name mismatch says little without the name that came. */
    private fun describeCertificate(url: String, failure: PageError) {
        val webContents = tab?.webContents ?: return
        if (failedUrl != url || state.error != failure) return
        PageBridge.describeCertificate(webContents) { json ->
            val certificate = json?.let(ServerCertificate::fromJson) ?: return@describeCertificate
            if (failedUrl == url && state.error == failure) update { copy(error = failure.copy(certificate = certificate)) }
        }
    }

    private val observer = object : TabObserver {
        override fun onContentChanged(tab: Tab) = attach(tab)

        override fun onUrlUpdated(tab: Tab) = updateNavigation(tab)

        override fun onTitleUpdated(tab: Tab) = updateNavigation(tab)

        override fun onNavigationStateChanged() {
            tab?.let(::updateNavigation)
        }

        override fun onLoadStarted(tab: Tab, toDifferentDocument: Boolean) {
            isAsleep = false
            if (toDifferentDocument) update { copy(isLoading = true, progress = 0f) }
        }

        override fun onLoadStopped(tab: Tab, toDifferentDocument: Boolean) {
            updateNavigation(tab)
            update { copy(isLoading = false, progress = 1f) }
            if (!owner.isSelected(this@ChromiumPage)) owner.view.post { owner.engine.sleepingPages.settle() }
        }

        override fun onLoadProgressChanged(tab: Tab, progress: Float) = update { copy(progress = progress) }

        override fun onDidFinishNavigationInPrimaryMainFrame(tab: Tab, navigation: NavigationHandle) {
            if (!navigation.hasCommitted() || navigation.isSameDocument) return updateNavigation(tab)
            val url = navigation.url.spec
            val code = navigation.errorCode()
            if (navigation.isErrorPage && code == ASKS_TO_SIGN_IN) {
                // An empty page stands behind the question. After a refusal Chrome loads the server's own page.
                failedUrl = null
                return update { copy(url = url, title = "", isLoading = false, error = null) }
            }
            if (navigation.isErrorPage) {
                failedUrl = url
                val isInsecure = code == BLOCKED && owner.engine.isHttpsOnly && url.startsWith("http:")
                val kind = if (isInsecure) PageError.Kind.INSECURE else errorKind(code)
                val error = PageError(kind, navigation.errorDescription().orEmpty(), code)
                owner.questions.cancel(id)
                update { copy(url = url, title = "", isLoading = false, error = error) }
                if (kind == PageError.Kind.OTHER) owner.view.post { showWarning(url) }
                if (kind == PageError.Kind.CERTIFICATE) owner.view.post { describeCertificate(url, error) }
                return
            }
            val isSameAddress = documentUrl == address(url)
            documentUrl = address(url)
            failedUrl = null
            isCrashed = false
            passwordsGiven.clear()
            update { copy(error = null) }
            updateNavigation(tab)
            applyTextZoom()
            owner.onDocument(this@ChromiumPage)
            owner.tools.onDocument(id, isSameAddress)
            // The rules may still be on their way when the first page of a launch loads.
            if (!owner.engine.rules.isReady) {
                owner.engine.rules.hidingScript(url, url, true) { if (documentUrl == address(url)) evaluate(it) {} }
            }
        }

        override fun onDocumentLoadedInPrimaryMainFrame(tab: Tab) {
            if (state.error != null) return
            owner.tools.onLoaded(id)
        }

        override fun onAlertStateChanged(tab: Tab, alertState: Int) =
            update { copy(isPlayingAudio = alertState == TabAlert.AUDIO_PLAYING) }

        override fun onBrowserControlsOffsetChanged(
            tab: Tab,
            topControlsOffset: Int,
            bottomControlsOffset: Int,
            contentOffset: Int,
            topControlsMinHeightOffset: Int,
            bottomControlsMinHeightOffset: Int,
        ) = owner.onBar(this@ChromiumPage, bottomControlsOffset)

        /** Android ends the processes of pages to free memory. Such a page loads again when it shows. */
        override fun onCrash(tab: Tab) {
            if (isAsleep) return
            owner.questions.cancel(id)
            update { copy(isLoading = false, isReading = false, isTranslated = false, isPlayingAudio = false) }
            val now = SystemClock.elapsedRealtime()
            val hasJustCrashed = lastCrash != 0L && now - lastCrash < CRASH_RETRY_MILLIS
            lastCrash = now
            when {
                // Behind another tab or another app the memory it gave back is still wanted.
                !owner.isSelected(this@ChromiumPage) || !owner.isOnScreen -> isCrashed = true
                hasJustCrashed -> update { copy(error = PageError(PageError.Kind.CRASHED)) }
                // Chrome is still telling others about the end of this one.
                else -> owner.view.post(::reload)
            }
        }

        override fun onFindResultAvailable(result: FindNotificationDetails) {
            onFound?.invoke(result.activeMatchOrdinal.coerceAtLeast(0), result.numberOfMatches, result.finalUpdate)
        }

        override fun onDestroyed(tab: Tab) {
            this@ChromiumPage.tab = null
            finder = null
            owner.onTabDestroyed(this@ChromiumPage)
        }
    }

    private val fields = object : ImeEventObserver {
        override fun onNodeAttributeUpdated(isEditable: Boolean, isPassword: Boolean) {
            if (isEditable && isPassword) owner.listener?.onPasswordField(id)
        }
    }

    private val gestures = object : GestureStateListener() {
        override fun onTouchDown() {
            isTouching = true
            leavesPinch = false
        }

        override fun onTouchUp() {
            isTouching = false
            report()
        }

        override fun onScrollOffsetOrExtentChanged(scrollOffsetY: Int, scrollExtentY: Int) = report()

        private fun report() {
            val coordinates = tab?.webContents?.let(RenderCoordinates::fromWebContents) ?: return
            owner.onScroll(
                this@ChromiumPage,
                PageScroll(
                    coordinates.scrollYPixInt,
                    coordinates.contentHeightPixInt,
                    coordinates.lastFrameViewportHeightPixInt,
                    isTouching,
                ),
            )
        }
    }

    /** Chromium's pull past the top, once the page has not taken the drag itself. */
    private val pull = object : OverscrollRefreshHandler {
        private var distance = 0f
        private var isPulling = false

        /** Going back by a swipe from the edge is the system's. */
        override fun start(type: Int, initiatingEdge: Int): Boolean {
            isPulling = type == OverscrollAction.PULL_TO_REFRESH
            distance = 0f
            return isPulling
        }

        override fun pull(xDelta: Float, yDelta: Float) {
            if (!isPulling) return
            distance = (distance + yDelta).coerceAtLeast(0f)
            owner.onPull(this@ChromiumPage, distance, released = false)
        }

        override fun release(status: Int) = end()

        override fun reset() = end()

        private fun end() {
            if (!isPulling) return
            isPulling = false
            owner.onPull(this@ChromiumPage, distance, released = true)
        }

        override fun setEnabled(enabled: Boolean) = Unit
    }

    companion object {
        /** Chromium shows these itself. */
        private val OWN_SCHEMES = setOf("chrome", "chrome-extension", "chrome-untrusted", "devtools", "filesystem")

        private const val BLANK = "about:blank"

        private const val CRASH_RETRY_MILLIS = 15_000L

        /** What the browser shows for Chromium's address: a page made in memory is of the site that made it. */
        fun address(spec: String): String? = when {
            spec.isEmpty() -> null
            spec.startsWith("blob:") -> coreSitePermissionOrigin(spec.removePrefix("blob:"))?.let { "$it/" } ?: BLANK
            // The page Chrome draws for a PDF.
            spec.startsWith(UrlConstants.PDF_URL) -> PdfUtils.decodePdfPageUrl(spec) ?: spec
            spec.startsWith("$BLANK#") || spec.startsWith("$BLANK?") -> BLANK
            else -> spec
        }

        /** `ERR_INVALID_AUTH_CREDENTIALS`. */
        const val ASKS_TO_SIGN_IN = -338

        /** `ERR_BLOCKED_BY_CLIENT`. */
        private const val BLOCKED = -20

        /** Chromium's net errors by their ranges (`net/base/net_error_list.h`). */
        fun errorKind(code: Int): PageError.Kind = when (code) {
            -106 -> PageError.Kind.OFFLINE
            -105, -137 -> PageError.Kind.NAME_NOT_RESOLVED
            -7, -118 -> PageError.Kind.TIMED_OUT
            -301, -302 -> PageError.Kind.UNSUPPORTED
            in -299..-200 -> PageError.Kind.CERTIFICATE
            in -199..-100, -324 -> PageError.Kind.CONNECTION
            else -> if (code / 100 == -8) PageError.Kind.NAME_NOT_RESOLVED else PageError.Kind.OTHER
        }
    }
}

/** One of Chromium's zoom levels, as a factor. */
internal const val ZOOM_STEP = 1.2

/** The person has zoomed into the page. */
internal val WebContents.isZoomedIn: Boolean
    get() = RenderCoordinates.fromWebContents(this)?.let { it.pageScaleFactor > it.minPageScaleFactor + 0.01f } == true
