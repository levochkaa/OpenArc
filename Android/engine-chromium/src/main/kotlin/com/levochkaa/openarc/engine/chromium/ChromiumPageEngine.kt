package com.levochkaa.openarc.engine.chromium

import android.app.Activity
import android.app.ActivityManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Rect
import android.os.SystemClock
import android.view.View
import android.view.ViewGroup
import androidx.activity.OnBackPressedCallback
import androidx.constraintlayout.widget.ConstraintLayout.LayoutParams
import androidx.core.graphics.withClip
import androidx.core.graphics.withTranslation
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import com.levochkaa.openarc.engine.LinkPreview
import com.levochkaa.openarc.engine.PageAuthenticationResponse
import com.levochkaa.openarc.engine.PageDialog
import com.levochkaa.openarc.engine.PageDialogResponse
import com.levochkaa.openarc.engine.PageEngine
import com.levochkaa.openarc.engine.PageInsets
import com.levochkaa.openarc.engine.PageLayer
import com.levochkaa.openarc.engine.PagePermission
import com.levochkaa.openarc.engine.PageScroll
import com.levochkaa.openarc.engine.PageText
import com.levochkaa.openarc.engine.fillStrip
import com.levochkaa.openarc.engine.page.PageQuestions
import com.levochkaa.openarc.engine.page.PageScripts
import com.levochkaa.openarc.engine.page.PageTools
import com.levochkaa.openarc.engine.page.displayOrigin
import java.util.UUID
import kotlin.math.roundToInt
import org.chromium.base.supplier.ObservableSuppliers
import org.chromium.base.supplier.OneshotSupplier
import org.chromium.cc.input.BrowserControlsState
import org.chromium.chrome.browser.browser_controls.TopControlLayer
import org.chromium.chrome.browser.browser_controls.TopControlsStacker
import org.chromium.chrome.browser.compositor.CompositorViewHolder
import org.chromium.chrome.browser.fullscreen.FullscreenManager
import org.chromium.chrome.browser.fullscreen.FullscreenOptions
import org.chromium.chrome.browser.printing.TabPrinter
import org.chromium.chrome.browser.selection.SelectionPopupBackPressHandler
import org.chromium.chrome.browser.tab.Tab
import org.chromium.chrome.browser.tab.TabBrowserControlsConstraintsHelper
import org.chromium.chrome.browser.tab.TabHidingType
import org.chromium.chrome.browser.tabmodel.TabClosureParams
import org.chromium.chrome.browser.tabmodel.TabCreator
import org.chromium.chrome.browser.tabmodel.TabList
import org.chromium.chrome.browser.tabmodel.TabModelObserver
import org.chromium.chrome.browser.tabmodel.TabModelSelector
import org.chromium.chrome.browser.tabmodel.TabModelUtils
import org.chromium.chrome.browser.ui.browser_window.ChromeAndroidTask
import org.chromium.components.browser_ui.util.BrowserControlsVisibilityDelegate
import org.chromium.components.embedder_support.util.UrlConstants
import org.chromium.content_public.browser.WebContents
import org.chromium.printing.PrintManagerDelegateImpl
import org.chromium.printing.PrintingControllerImpl
import org.chromium.ui.KeyboardVisibilityDelegate
import org.chromium.ui.base.WindowAndroid
import org.chromium.url.GURL
import uniffi.openarc_core.coreFaviconRankedUrls

/**
 * One window's pages, each a tab of Chrome's in one view. Pages made before Chromium's native side runs, and pages
 * restored from the last launch, are only names and addresses until they show.
 */
class ChromiumPageEngine internal constructor(internal val engine: ChromiumEngine, internal val activity: ChromiumActivity) :
    PageEngine {
    override val view = PageHost(activity)
    override val layer get() = view
    override var listener: PageEngine.Listener? = null

    internal val questions = PageQuestions(
        activity,
        engine.texts,
        object : PageQuestions.Owner {
            override val listener get() = this@ChromiumPageEngine.listener
            override val appLinks get() = engine.appLinks

            override fun isSelected(pageId: String) = selected?.id == pageId

            /** Later: Chromium may be asking about a navigation, and one that starts meanwhile would delete it. */
            override fun follow(id: String, url: String) {
                view.post { if (!isShutDown) pages[id]?.follow(url) }
            }

            override fun onNoPageFollows(id: String) = closeAbandoned(id)
        },
    )

    internal val tools = PageTools(
        engine.scripts,
        { id, script, onResult -> pages[id]?.evaluate(script, onResult) ?: onResult(null) },
        { id, change -> pages[id]?.update(change) },
    )

    private val pages = LinkedHashMap<String, ChromiumPage>()
    private var selected: ChromiumPage? = null
    private var minimumInsets = PageInsets()
    private var maximumInsets = PageInsets()
    private var finding: ChromiumPage? = null

    /** The keyboard is up for the page and covers the bar. */
    private var isTyping = false

    /** Null until Chromium's native side runs, and after the window closes. */
    internal var selector: TabModelSelector? = null
        private set
    internal var toolbar: ChromiumToolbar? = null

    /** The page whose tab is being made: Chrome announces a tab before it returns it. */
    private var creating: ChromiumPage? = null

    /** Chrome selects tabs while one is made, chosen or closed here; those changes are not an extension's. */
    private var isChangingTabs = false
    private var isShutDown = false

    init {
        engine.pageEngines += this
    }

    internal val isStarted get() = selector != null

    /** False while another app covers the window. */
    internal val isOnScreen get() = activity.lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)

    internal fun attach(holder: CompositorViewHolder) = view.attach(holder)

    internal fun start(selector: TabModelSelector, task: OneshotSupplier<ChromeAndroidTask>) {
        this.selector = selector
        selector.addObserverToAllModels(TabsObserver())
        activity.fullscreenManager.addObserver(Fullscreen())
        activity.windowAndroid?.let(::overlayKeyboard)
        activity.windowAndroid?.keyboardDelegate?.addKeyboardVisibilityListener(
            object : KeyboardVisibilityDelegate.KeyboardVisibilityListener {
                // The viewer for PDF files lifts its search over the keyboard by itself, from where the bar leaves it.
                override fun keyboardVisibilityChanged(isVisible: Boolean) =
                    type(isVisible && view.hasFocus() && selected?.pdf == null)
            },
        )
        activity.lifecycle.addObserver(
            LifecycleEventObserver { _, event ->
                // A page that ended behind another app loads again now.
                if (event == Lifecycle.Event.ON_START) selected?.onShown()
                if (event == Lifecycle.Event.ON_STOP) view.post { if (engine.pageEngines.none { it.isOnScreen }) engine.sleepingPages.onLeft() }
            },
        )
        placeControls()
        activity.topControls.addControl(topStrip)
        placeTop()
        clearSelectionOnBack(SelectionPopupBackPressHandler(selector))
        task.runSyncOrOnAvailable { toolbar = ChromiumToolbar.add(this, it) }
        pages.values.filter { it.loadsHidden || it === selected }.forEach { it.start() }
        pages.values.filter { it.isWaiting }.forEach(::makeWaiting)
    }

    /** Extensions see the tabs Chromium has, so a page that is not on screen gets one too, asleep. */
    private fun makeWaiting(page: ChromiumPage) = engine.rules.whenReady {
        val profile = selector?.getModel(false)?.profile
        if (profile != null && pages[page.id] === page && page.isWaiting) page.wait(profile)
    }

    /**
     * Chromium takes it that the keyboard makes the pages' view smaller. This view stays as it is, so the keyboard counts
     * as something lying over it, as Chrome's strip above the keyboard does. The keyboard of the browser's own fields
     * leaves the page alone. Chromium counts it from the system's bar up, and the pages go on behind that bar.
     */
    private fun overlayKeyboard(window: WindowAndroid) {
        val keyboard = window.insetObserver?.supplierForKeyboardInset ?: return
        val covered = ObservableSuppliers.createNonNull(0)
        keyboard.addSyncObserver {
            val height = if (it > 0 && view.hasFocus()) it + systemBar else 0
            val isTaller = height > covered.get()
            covered.set(height)
            view.removeCallbacks(revealField)
            if (isTaller) view.postDelayed(revealField, REVEAL_TIME)
        }
        window.applicationBottomInsetTracker.run {
            setKeyboardInsetSupplier(null)
            setKeyboardAccessoryInsetSupplier(covered)
        }
    }

    /**
     * Chromium scrolls to the field once the keyboard has made the window smaller. From Android 11 the window learns of
     * the keyboard before Chromium does, so it sees no change and leaves the field under the keyboard.
     */
    private val revealField = Runnable { selected?.tab?.webContents?.scrollFocusedEditableNodeIntoView() }

    /** The height of the system's bar at the window's bottom. */
    private val systemBar
        get() = ViewCompat.getRootWindowInsets(view)?.getInsets(WindowInsetsCompat.Type.systemBars())?.bottom ?: 0

    /** Back ends a selection in the page before it does anything else. */
    private fun clearSelectionOnBack(selection: SelectionPopupBackPressHandler) {
        val back = object : OnBackPressedCallback(false) {
            override fun handleOnBackPressed() {
                selection.handleBackPress()
            }
        }
        activity.onBackPressedDispatcher.addCallback(back)
        selection.handleBackPressChangedSupplier.addSyncObserverAndPostIfNonNull { back.isEnabled = it }
    }

    internal fun page(tab: Tab): ChromiumPage? = creating ?: pages.values.firstOrNull { it.tab === tab }

    internal fun page(id: String): ChromiumPage? = pages[id]

    internal val selectedPage: ChromiumPage? get() = selected

    /** Pages with a tab, the selected one first. */
    internal val livePages: List<ChromiumPage> get() = pages.values.filter { it.tab != null }.sortedBy { it !== selected }

    internal val hasPrivatePages get() = pages.values.any { it.isPrivate } || preview?.isPrivate == true

    internal fun isSelected(page: ChromiumPage) = selected === page

    internal fun emit(page: ChromiumPage) {
        if (pages[page.id] === page) listener?.onState(page.id, page.state)
    }

    internal fun onPreferencesChanged() {
        pages.values.forEach { it.tab?.webContents?.notifyRendererPreferenceUpdate() }
        // Darkening changes no style in the page, so nothing else has it report its colors again.
        selected?.evaluate(PageScripts.REPORT_COLORS) {}
    }

    // Pages

    override fun createPage(id: String, url: String, isPrivate: Boolean) {
        if (id in pages) return
        val page = ChromiumPage(this, id, isPrivate, url)
        pages[id] = page
        val kept = kept?.takeIf { it.url == url && it.isPrivate == isPrivate }
        if (kept == null || !page.adopt(kept)) page.load(url)
    }

    // A link's page, live over its menu

    internal var preview: ChromiumLinkPreview? = null
        private set

    /** The preview the page made next takes. */
    private var kept: ChromiumLinkPreview? = null

    override fun previewLink(url: String): LinkPreview? {
        val page = selected ?: return null
        val profile = page.tab?.profile ?: return null
        val window = activity.windowAndroid ?: return null
        // The menu may open such a link, but the private window's page is not to load outside it.
        if (!page.isPrivate && engine.opensPrivately(url)) return null
        val creator = activity.tabCreatorManagerSupplier.get()?.getTabCreator(page.isPrivate) ?: return null
        preview?.close()
        return ChromiumLinkPreview.make(this, window, creator, profile, url, page.isPrivate)?.also {
            preview = it
            it.load()
        }
    }

    internal fun keepPreview(preview: ChromiumLinkPreview, open: () -> Unit) {
        kept = preview
        try {
            open()
        } finally {
            kept = null
        }
    }

    internal fun onPreviewOver(over: ChromiumLinkPreview) {
        if (preview === over) preview = null
        if (over.isPrivate) view.post { engine.dropPrivateData() }
    }

    override fun restorePage(id: String, url: String, title: String, state: ByteArray?) {
        if (id in pages) return
        val page = ChromiumPage(this, id, isPrivate = false, url, title, state)
        pages[id] = page
        emit(page)
        // The one to show is selected right after this.
        view.post { makeWaiting(page) }
    }

    /** Runs [make], which makes [page]'s tab. */
    internal fun makeTab(page: ChromiumPage, make: (TabCreator) -> Tab?): Tab? {
        val creators = activity.tabCreatorManagerSupplier.get() ?: return null
        creating = page
        try {
            return changingTabs { make(creators.getTabCreator(page.isPrivate)) }
        } finally {
            creating = null
        }
    }

    private inline fun <T> changingTabs(change: () -> T): T {
        val was = isChangingTabs
        isChangingTabs = true
        try {
            return change()
        } finally {
            isChangingTabs = was
        }
    }

    internal fun clearHistory() = pages.values.filter { !it.isPrivate }.forEach { it.clearHistory() }

    override fun saveState(id: String): ByteArray? = pages[id]?.saveState()

    override fun isPrivate(id: String): Boolean = pages[id]?.isPrivate == true

    override fun select(id: String?) {
        val page = id?.let { pages[it] }
        if (page === selected) return
        stopFinding()
        exitFullscreen()
        selected?.let { questions.cancel(it.id) }
        view.pull = 0f
        val last = selected
        last?.onSeen()
        page?.onSeen()
        selected = page
        view.isShown(page != null)
        if (page != null) view.changePage()
        if (page == null) last?.tab?.hide(TabHidingType.TAB_SWITCHER_SHOWN)
        if (page?.tab == null) activity.miniPlayer.show(null)
        if (page != null && isStarted) if (page.tab == null) page.start() else show(page)
    }

    internal fun show(page: ChromiumPage) {
        val selector = selector ?: return
        val tab = page.tab ?: return
        changingTabs {
            selector.selectModel(page.isPrivate)
            TabModelUtils.setIndex(selector.getModel(page.isPrivate), selector.getModel(page.isPrivate).indexOf(tab))
        }
        page.onShown()
        activity.miniPlayer.show(tab.webContents)
        // Once Chrome has hidden the page before it.
        view.post { engine.sleepingPages.settle() }
    }

    override fun load(id: String, url: String) {
        pages[id]?.load(url)
    }

    override fun onSentByApp(id: String, url: String) {
        pages[id]?.links?.onSent(url)
    }

    override fun goBack(id: String) {
        pages[id]?.tab?.takeIf { it.canGoBack() }?.goBack()
    }

    override fun goForward(id: String) {
        pages[id]?.tab?.takeIf { it.canGoForward() }?.goForward()
    }

    override fun reload(id: String) {
        pages[id]?.reload()
    }

    override fun stop(id: String) {
        pages[id]?.tab?.stopLoading()
    }

    override fun close(id: String) {
        val page = pages[id] ?: return
        if (selected === page) select(null)
        forget(page)
        val tab = page.detach() ?: return
        // Chrome shows a neighbour of the selected tab it closes. By then the workspace has chosen the next one.
        view.post {
            if (isShutDown) return@post
            changingTabs { closeTab(tab, page.isPrivate) }
            if (page.isPrivate) engine.dropPrivateData()
        }
    }

    private fun closeTab(tab: Tab, isPrivate: Boolean) {
        val model = selector?.getModel(isPrivate) ?: return
        if (tab.isDestroyed || model.indexOf(tab) == TabList.INVALID_TAB_INDEX) return
        model.tabRemover.forceCloseTabs(
            TabClosureParams.closeTab(tab).allowUndo(false).saveToTabRestoreService(false).build(),
        )
        val shown = selected ?: return selector?.currentTab?.hide(TabHidingType.TAB_SWITCHER_SHOWN) ?: Unit
        // Chrome went to a tab that opened itself, and the workspace refused it.
        if (shown.tab != null && selector?.currentTab !== shown.tab) show(shown)
    }

    /** The address a tab was opened for turned out to be a file. Chromium closes such a tab, but not a window's only one. */
    internal fun closeEmpty(address: GURL) {
        val page = pages.values.firstOrNull { it.isEmpty && it.state.url?.let(::GURL) == address } ?: return
        val tab = page.tab ?: return
        view.post { if (!isShutDown) closeTab(tab, page.isPrivate) }
    }

    /** A link to another app opened a tab of its own, which has nothing to show once the app or the person took the link. */
    private fun closeAbandoned(id: String) {
        val page = pages[id] ?: return
        page.isAbandoned = true
        // Later, as in `follow`. The person may load something else in it instead.
        view.post {
            val tab = page.tab
            if (!isShutDown && tab != null && page.isAbandoned && page.isEmpty) closeTab(tab, page.isPrivate)
        }
    }

    private fun forget(page: ChromiumPage) {
        questions.cancel(page.id)
        pages.remove(page.id)
        tools.onClosed(page.id)
    }

    /** Chrome closed the tab: its page or an extension asked for it. */
    internal fun onTabDestroyed(page: ChromiumPage) {
        if (isShutDown || pages[page.id] !== page) return
        if (selected === page) {
            stopFinding()
            selected = null
            view.isShown(false)
        }
        forget(page)
        listener?.onClosed(page.id)
        if (page.isPrivate) view.post { engine.dropPrivateData() }
    }

    override fun shutdown() {
        if (isShutDown) return
        isShutDown = true
        stopFinding()
        preview?.close()
        if (hasPrivatePages) view.post { engine.dropPrivateData() }
        pages.values.forEach { it.detach() }
        pages.clear()
        selected = null
        selector = null
        listener = null
        engine.pageEngines -= this
    }

    private inner class TabsObserver : TabModelObserver {
        override fun didAddTab(tab: Tab, type: Int, creationState: Int, markedForSelection: Boolean) {
            val made = creating
            if (made != null) return made.attach(tab)
            if (pages.values.any { it.tab === tab }) return
            // A page's window, or a tab an extension opened.
            val url = ChromiumPage.address(tab.url.spec)
            val page = ChromiumPage(this@ChromiumPageEngine, UUID.randomUUID().toString(), tab.isOffTheRecord, url, isPopup = true)
            pages[page.id] = page
            page.attach(tab)
            val opener = pages.values.firstOrNull { it.tab?.id == tab.parentId }
            page.openerUrl = opener?.let { it.documentUrl ?: it.state.url }
            val report = { address: String? ->
                listener?.onPopupCreated(page.id, address, opener?.id, inBackground = !markedForSelection)
                // The window did not know the page yet when it was attached.
                emit(page)
            }
            val isExtensions = opener == null || opener.state.url?.startsWith(EXTENSION_PREFIX) == true
            if (url != null || !isExtensions) return report(url)
            // Its load begins once the tab is there. A page of the browser's own is known by it, before anyone sees the tab.
            view.post {
                if (pages[page.id] !== page) return@post
                val start = page.tab?.webContents?.navigationController?.pendingEntry?.url?.spec
                report(start?.takeIf { it.startsWith(UrlConstants.CHROME_URL_PREFIX) })
            }
        }

        override fun didSelectTab(tab: Tab, type: Int, lastId: Int) {
            if (isChangingTabs || selected?.tab === tab) return
            val page = pages.values.firstOrNull { it.tab === tab } ?: return
            listener?.onActivate(page.id)
        }
    }

    // Questions

    override fun setDialogsAllowed(allowed: Boolean) = questions.setAllowed(allowed, selected?.id)

    /** Chromium shows the dialogs of the visible page only. */
    internal fun askDialog(kind: PageDialog.Kind, message: String, finish: (PageDialogResponse) -> Unit): String? {
        val page = selected
        if (page == null) {
            finish(PageDialogResponse.Cancel)
            return null
        }
        return questions.ask(page.id, kind, displayOrigin(page.documentUrl ?: page.state.url), message, finish)
    }

    internal fun onPasskeyRefused(contents: WebContents) {
        pages.values.firstOrNull { it.tab?.webContents === contents }?.let { listener?.onPasskeyRefused(it.id) }
    }

    internal fun askAuthentication(tab: Tab, origin: String, finish: (PageAuthenticationResponse) -> Unit): String? {
        val page = page(tab)
        if (page == null) {
            finish(PageAuthenticationResponse.Cancel)
            return null
        }
        return questions.askAuthentication(page.id, origin.removePrefix("https://"), null, page.passwordsGiven[origin] ?: 0) {
            if (it is PageAuthenticationResponse.Credentials) page.passwordsGiven.merge(origin, 1, Int::plus)
            finish(it)
        }
    }

    override fun answer(dialogId: String, response: PageDialogResponse) = questions.answer(dialogId, response)

    override fun answer(authenticationId: String, response: PageAuthenticationResponse) =
        questions.answer(authenticationId, response)

    /** Chromium asks for permissions in its own dialog. */
    override fun answerPermission(requestId: String, granted: Set<PagePermission>, remember: Boolean) = Unit

    // The page on screen

    internal fun onScroll(page: ChromiumPage, scroll: PageScroll) {
        if (!isSelected(page)) return
        view.scrolled(scroll.offset)
        listener?.onScroll(page.id, scroll)
    }

    internal fun onPull(page: ChromiumPage, distance: Float, released: Boolean) {
        if (isSelected(page)) listener?.onPull(page.id, distance, released)
    }

    /** Shows Chrome's tab [tabId], with its window when that is not [from]. False when it is not here. */
    internal fun show(tabId: Int, from: Activity): Boolean {
        val page = pages.values.firstOrNull { it.tab?.id == tabId } ?: return false
        if (activity !== from) activity.getSystemService(ActivityManager::class.java).moveTaskToFront(activity.taskId, 0)
        listener?.onActivate(page.id)
        return true
    }

    override fun setInsets(insets: PageInsets) {
        val movesTop = view.insets.top != insets.top
        view.insets = insets
        if (movesTop) placeTop()
        // With the bar gone from the screen the system's bar lies over the page itself.
        selected?.leaveRoom((systemBar - insets.bottom).coerceAtLeast(0))
    }

    override fun setInsetRange(minimum: PageInsets, maximum: PageInsets) {
        minimumInsets = minimum
        maximumInsets = maximum
        placeControls()
    }

    /** Chromium takes the bottom bar for its own, so what a site fixes to the bottom stands on it and moves with it. */
    private fun placeControls() {
        if (!isStarted) return
        if (hasNoBar) return activity.chromeControls.setBottomControlsHeight(0, 0)
        activity.chromeControls.setBottomControlsHeight(maximumInsets.bottom, minimumInsets.bottom)
        placeBar(isShown = !isBarDown, isAnimated = false)
    }

    override val canReachBehindTop get() = true

    override var reachesBehindTop = false
        set(value) {
            if (field == value) return
            field = value
            placeTop()
        }

    /**
     * Chromium takes the strip under the status bar for top controls that never leave. The page begins below them and keeps
     * there what a site pins to its top, and page-behind-status-bar.patch draws what has scrolled off behind them. The
     * viewer for PDF files keeps below them by itself. Nothing here may differ from tab to tab: a page shown in a view
     * that only just changed its size stands off by the strip for a few frames.
     */
    private fun placeTop() {
        view.isBehindTop = reachesBehindTop
        if (!isStarted) return
        activity.topControls.requestLayerUpdateSync(false)
    }

    private val topStrip = object : TopControlLayer {
        override fun getTopControlType() = TopControlsStacker.TopControlType.TOP_SCALP

        override fun getTopControlHeight() = view.strip

        override fun getTopControlVisibility() =
            if (view.strip > 0) TopControlsStacker.TopControlVisibility.VISIBLE else TopControlsStacker.TopControlVisibility.HIDDEN

        override fun getScrollBehavior() = TopControlsStacker.ScrollBehavior.NEVER_SCROLLABLE
    }

    override fun scrollOffset(id: String): Int = pages[id]?.scrollOffset ?: 0

    private val hasNoBar get() = view.isFullscreen || isTyping

    // The bar moves with the page in Chromium's compositor (bottom-bar-scroll.patch), and the browser's follows.

    /** Whether scrolling may take the bar down, for every tab of the window: only the one on screen has it. */
    internal val barRule = BrowserControlsVisibilityDelegate(BrowserControlsState.BOTH)
    private var isBarDown = false

    /** Until Chromium has shown the bar at once, or this time, what it reports is from before. */
    private var barDue = 0L

    override val movesBar get() = true

    override fun setBarCollapses(collapses: Boolean) =
        barRule.set(if (collapses) BrowserControlsState.BOTH else BrowserControlsState.SHOWN)

    override fun showBar(isAnimated: Boolean) {
        isBarDown = false
        placeBar(isShown = true, isAnimated)
    }

    private fun placeBar(isShown: Boolean, isAnimated: Boolean) {
        val tab = selected?.tab?.takeIf { it.webContents != null } ?: return
        if (isShown && !isAnimated) barDue = SystemClock.uptimeMillis() + BAR_TIME
        val state = if (isShown) BrowserControlsState.SHOWN else BrowserControlsState.HIDDEN
        TabBrowserControlsConstraintsHelper.update(tab, state, isAnimated)
    }

    /** A process new to the page starts without the bar. */
    internal fun onDocument(page: ChromiumPage) {
        if (isSelected(page) && !hasNoBar) showBar(isAnimated = false)
    }

    internal fun onBar(page: ChromiumPage, down: Int) {
        if (!isSelected(page) || hasNoBar || down > 0 && SystemClock.uptimeMillis() < barDue) return
        barDue = 0
        isBarDown = down > 0 && down >= maximumInsets.bottom - minimumInsets.bottom
        listener?.onBar(page.id, down)
    }

    private fun type(isTyping: Boolean) {
        if (this.isTyping == isTyping) return
        this.isTyping = isTyping
        placeControls()
    }

    override fun setPullOffset(offset: Float) {
        view.pull = offset
    }

    private inner class Fullscreen : FullscreenManager.Observer {
        override fun onEnterFullscreen(tab: Tab, options: FullscreenOptions) = onChanged(tab, true)

        override fun onExitFullscreen(tab: Tab) = onChanged(tab, false)

        private fun onChanged(tab: Tab, isFullscreen: Boolean) {
            if (view.isFullscreen == isFullscreen) return
            view.isFullscreen = isFullscreen
            placeControls()
            placeTop()
            page(tab)?.let { listener?.onFullscreen(it.id, isFullscreen) }
        }
    }

    override fun setClient(packageName: String?) {
        questions.client = packageName
    }

    override fun setMiniPlayerAllowed(isAllowed: Boolean) {
        activity.miniPlayer.isAllowed = isAllowed
    }

    override fun exitFullscreen(): Boolean {
        // Not through the fullscreen manager: it would put the window right and leave the page's video as it is.
        val access = activity.exclusiveAccess.takeIf { isStarted } ?: return false
        if (!access.hasExclusiveAccess() && !activity.fullscreenManager.persistentFullscreenMode) return false
        access.exitExclusiveAccess()
        return true
    }

    override fun snapshot(id: String, area: Rect?, width: Int, completion: (Bitmap?) -> Unit) {
        val page = pages[id]
        completion(if (page == null || !isSelected(page) || page.state.error != null) null else view.snapshot(area, width, page))
    }

    override fun hasDrawn(id: String): Boolean = pages[id]?.let { isSelected(it) && !it.isMovingIn } == true && view.hasDrawn

    override fun print(id: String) {
        val page = pages[id] ?: return
        page.pdf?.let { pdf -> return pdf.uri?.let { PdfPrinting(activity, it, pdf.title).start() } ?: Unit }
        val tab = page.tab ?: return
        val controller = PrintingControllerImpl.getInstance(tab.windowAndroid ?: return) ?: return
        if (!controller.isBusy) controller.startPrint(TabPrinter(tab), PrintManagerDelegateImpl(activity))
    }

    override fun savePdf(id: String) {
        pages[id]?.pdf?.download()
    }

    override fun findInPdf(id: String, isFinding: Boolean) {
        pages[id]?.findInPdf(isFinding)
    }

    // Find on Page

    override fun find(id: String, query: String, onResult: (current: Int, total: Int, isFinal: Boolean) -> Unit) {
        val page = pages[id]?.takeIf { it.tab?.webContents != null } ?: return onResult(0, 0, true)
        if (finding !== page) stopFinding()
        finding = page
        page.find(query, onResult)
    }

    override fun findNext(forward: Boolean) {
        finding?.findNext(forward)
    }

    override fun stopFinding() {
        finding?.stopFinding()
        finding = null
    }

    // Settings and text of one page

    override fun isZoomedIn(id: String): Boolean = pages[id]?.isZoomedIn != false

    override fun leavesPinch(id: String): Boolean = pages[id]?.leavesPinch == true

    override fun textZoom(id: String): Float = pages[id]?.textZoom ?: 1f

    override fun setTextZoom(id: String, zoom: Float) {
        pages[id]?.setTextZoom(zoom)
    }

    override fun prefersDesktopSite(id: String): Boolean = pages[id]?.prefersDesktop == true

    override fun setDesktopSitesByDefault(isDefault: Boolean) = engine.setDesktopSitesByDefault(isDefault)

    override fun setPrefersDesktopSite(id: String, prefersDesktop: Boolean) {
        pages[id]?.setPrefersDesktop(prefersDesktop)
    }

    override fun iconUrls(id: String, completion: (List<String>) -> Unit) {
        val page = pages[id]
        if (page?.tab == null || page.state.isLoading || page.state.error != null) return completion(emptyList())
        tools.icons(id) { rows -> completion(coreFaviconRankedUrls(rows, page.state.url)) }
    }

    override fun webApp(id: String, completion: (String?) -> Unit) {
        val page = pages[id]
        if (page?.tab == null || page.state.isLoading || page.state.error != null) return completion(null)
        tools.webApp(id, completion)
    }

    override fun setReading(id: String, isReading: Boolean) {
        val state = pages[id]?.state ?: return
        if (state.isReading == isReading) return
        tools.setReading(id, isReading, engine.texts.normalPage(), state.url?.let { GURL(it).host }.orEmpty())
    }

    override fun pageText(id: String, completion: (PageText?) -> Unit) = tools.pageText(id, completion)

    override fun applyTranslation(id: String, start: Int, texts: List<String>) = tools.applyTranslation(id, start, texts)

    override fun restoreOriginalText(id: String) = tools.restoreOriginalText(id)

    override fun readableText(id: String, limit: Int, completion: (String?) -> Unit) = tools.readableText(id, limit, completion)

    private companion object {
        /** By then the page knows how much of it the keyboard leaves. */
        const val REVEAL_TIME = 150L

        const val BAR_TIME = 300L

        const val EXTENSION_PREFIX = "chrome-extension:"
    }
}

/**
 * Holds Chromium's page view behind the browser's bars. The page starts below the top inset, and is drawn behind it only
 * with [isBehindTop]. It reaches behind the bottom bar, which Chromium knows as its own bottom controls.
 */
class PageHost internal constructor(activity: ChromiumActivity) : android.widget.FrameLayout(activity), PageLayer {
    private var holder: CompositorViewHolder? = null
    private val surface get() = holder?.descendant<PageSurface>()
    private var isPageShown = false

    internal var insets = PageInsets()
        set(value) {
            if (field == value) return
            field = value
            place()
        }

    internal var isFullscreen = false
        set(value) {
            field = value
            place()
        }

    /** Chromium's view takes the top inset too, and the page in it begins [strip] lower. */
    internal var isBehindTop = false
        set(value) {
            if (field == value) return
            field = value
            place()
        }

    internal val strip get() = if (isBehindTop && !isFullscreen) insets.top else 0

    internal var pull = 0f
        set(value) {
            field = value
            holder?.translationY = value
        }

    internal fun attach(holder: CompositorViewHolder) {
        (holder.parent as? ViewGroup)?.removeView(holder)
        this.holder = holder
        addView(holder, 0, params())
        isShown(isPageShown)
    }

    /** Hidden rather than gone: the surface stays, so the next page shows at once. */
    internal fun isShown(isShown: Boolean) {
        isPageShown = isShown
        holder?.alpha = if (isShown) 1f else 0f
    }

    internal fun changePage() {
        surface?.changePage()
    }

    private fun place() {
        holder?.layoutParams = params()
    }

    private fun params() = LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT).apply {
        if (!isFullscreen) setMargins(insets.left, insets.top - strip, insets.right, 0)
    }

    internal val hasDrawn: Boolean get() = surface?.showsPage == true

    internal fun afterNextFrame(action: () -> Unit) {
        surface?.afterNextFrame(action)
    }

    internal fun snapshot(area: Rect?, width: Int, page: ChromiumPage): Bitmap? {
        val holder = holder ?: return null
        val source = area ?: Rect(0, 0, this.width, height)
        if (source.isEmpty || width <= 0 || holder.width == 0 || holder.height == 0) return null
        val scale = width.toFloat() / source.width()
        val picture = surface?.snapshot(
            (holder.width * scale).roundToInt().coerceAtLeast(1),
            (holder.height * scale).roundToInt().coerceAtLeast(1),
        ) ?: return null
        val bitmap = Bitmap.createBitmap(width, (source.height() * scale).roundToInt().coerceAtLeast(1), Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        // The strip above the page is the browser's own, in this color.
        canvas.drawColor(page.state.statusColor ?: Color.WHITE)
        canvas.drawBitmap(picture, (holder.left - source.left) * scale, (holder.top - source.top) * scale, null)
        picture.recycle()
        // Where the page shows behind the strip, the strip has its color only as far down as on the screen.
        val gap = if (strip == 0) holder.top else page.state.statusGap(strip, page.scrollOffset)
        if (strip > 0) canvas.withClip(0f, 0f, width.toFloat(), (gap - source.top) * scale) {
            drawColor(page.state.statusColor ?: Color.WHITE)
        }
        // The browser draws this color under its bar as well.
        val barTop = ((this.height - insets.bottom - source.top) * scale).toInt()
        if (page.pdf == null && !isFullscreen && barTop in 1..<bitmap.height) {
            val color = page.state.edgeColor ?: if (page.state.endsInFrame) bitmap.mainColorOfLine(barTop - 1) else null
            if (color != null) canvas.withClip(0, barTop, width, bitmap.height) { drawColor(color) }
        }
        page.pdf?.view?.let { viewer ->
            // Views drawn over Chromium's own surface.
            val end = ((pageTop - source.top + viewer.height) * scale).toInt()
            canvas.withTranslation((holder.left - source.left) * scale, (pageTop - source.top) * scale) {
                scale(scale, scale)
                runCatching { viewer.draw(this) }
            }
            // The viewer ends where the bar begins. What most of its last line has goes on under the bar.
            if (end in 1..<bitmap.height) {
                val color = bitmap.mainColorOfLine(end - 1)
                canvas.withClip(0, end, width, bitmap.height) { drawColor(color) }
            }
        }
        if (page.state.statusColor == null && gap >= strip) {
            val dp = resources.displayMetrics.density * scale
            bitmap.fillStrip(top = ((gap - source.top) * scale).roundToInt(), depth = (16 * dp).roundToInt())
        }
        return bitmap
    }

    // The layer the page is in

    override val view: View get() = this
    override var onPicture: () -> Unit = {}

    override fun want(area: Rect) {
        val holder = holder?.takeIf { isPageShown } ?: return
        val surface = surface ?: return
        surface.onPicture = onPicture
        surface.want(Rect(area).apply { offset(-holder.left, -(holder.top + pull.roundToInt())) })
    }

    internal fun scrolled(offset: Int) {
        surface?.scrolled(offset)
    }

    override fun draw(canvas: Canvas, paint: Paint) {
        val holder = holder?.takeIf { isPageShown } ?: return
        canvas.withTranslation(holder.left.toFloat(), holder.top + pull) { surface?.drawPicture(this, paint) }
    }

    override val hole: View? get() = holder?.descendant<PageHole>()

    override fun place(canvas: Canvas) {
        (hole as? PageHole)?.place(canvas)
    }

    private fun Bitmap.mainColorOfLine(y: Int): Int {
        val line = IntArray(width).also { getPixels(it, 0, width, 0, y, width, 1) }
        return line.toList().groupingBy { it }.eachCount().maxBy { it.value }.key
    }

    /** Where the page's own corner is in this view, in pixels. */
    internal val pageLeft get() = holder?.left ?: 0
    internal val pageTop get() = (holder?.top ?: 0) + strip
}
