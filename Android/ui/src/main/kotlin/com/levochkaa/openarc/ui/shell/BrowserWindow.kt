package com.levochkaa.openarc.ui.shell

import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Rect
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.WindowManager
import android.view.WindowManager.LayoutParams.FLAG_SECURE
import android.view.accessibility.AccessibilityManager
import android.widget.FrameLayout
import androidx.activity.ComponentActivity
import androidx.activity.enableEdgeToEdge
import androidx.core.graphics.createBitmap
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.core.view.isVisible
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.lifecycleScope
import androidx.window.layout.FoldingFeature
import com.levochkaa.openarc.data.Settings
import com.levochkaa.openarc.data.Tab
import com.levochkaa.openarc.data.Workspace
import com.levochkaa.openarc.data.WorkspaceState
import com.levochkaa.openarc.data.system.PasswordHintRules
import com.levochkaa.openarc.data.workspace.AppLink
import com.levochkaa.openarc.engine.PageEngine
import com.levochkaa.openarc.engine.PageHit
import com.levochkaa.openarc.engine.PageInsets
import com.levochkaa.openarc.engine.PageScroll
import com.levochkaa.openarc.engine.isDark
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Services
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.ShellScreen
import com.levochkaa.openarc.ui.ToastAction
import com.levochkaa.openarc.ui.ai.AiSetup
import com.levochkaa.openarc.ui.ai.AnswerScreen
import com.levochkaa.openarc.ui.ai.ChatView
import com.levochkaa.openarc.ui.ai.SummaryScreen
import com.levochkaa.openarc.ui.ai.VoiceAssistantView
import com.levochkaa.openarc.ui.extensions.ExtensionScreen
import com.levochkaa.openarc.ui.extensions.ExtensionsScreen
import com.levochkaa.openarc.ui.extensions.WindowExtensions
import com.levochkaa.openarc.ui.kit.GlassLevel
import com.levochkaa.openarc.ui.kit.Haptics
import com.levochkaa.openarc.ui.kit.Rehearsal
import com.levochkaa.openarc.ui.kit.Screen
import com.levochkaa.openarc.ui.kit.Sheet
import com.levochkaa.openarc.ui.kit.SheetOrigin
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.WindowEdges
import com.levochkaa.openarc.ui.kit.WindowView
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.kit.checkId
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.isFoldable
import com.levochkaa.openarc.ui.kit.isNight
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.onboarding.Onboarding
import com.levochkaa.openarc.ui.search.FindBar
import com.levochkaa.openarc.ui.settings.AppIconScreen
import com.levochkaa.openarc.ui.search.MenuCard
import com.levochkaa.openarc.ui.search.PageCommands
import com.levochkaa.openarc.ui.settings.SettingsScreen
import com.levochkaa.openarc.ui.spaces.AccountScreen
import com.levochkaa.openarc.ui.spaces.ArchiveScreen
import com.levochkaa.openarc.ui.spaces.DownloadsScreen
import com.levochkaa.openarc.ui.spaces.SpacesScreen
import com.levochkaa.openarc.ui.switcher.AppBackdrop
import com.levochkaa.openarc.ui.switcher.SwitcherScenes
import com.levochkaa.openarc.ui.system.Notifications
import com.levochkaa.openarc.ui.system.PasswordManager
import com.levochkaa.openarc.ui.tips.Tips
import java.util.UUID
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.launch

/**
 * One browser window: the page, the bar over it and everything that comes and goes between them. The parts each own one
 * kind of motion ([Panels], [Swipes], [Flights], [Switching], [BarMotion]); this class puts them together, follows the
 * workspace and answers what screens ask of their window.
 */
class BrowserWindow(
    internal val activity: ComponentActivity,
    override val services: Services,
    override val workspace: Workspace,
    /** Stands in for the device's own fold. */
    folds: Flow<FoldingFeature?>? = null,
) : Shell {
    internal enum class Mode { BROWSING, SEARCH, PAGE_MENU, SWITCHER }

    val view: WindowView

    // From the back to the front, first in the content, which the glass sees, then over it.
    private val backdrop: View
    internal val behind: CardLayer
    internal val shade: View
    private val logo: HomeLogo
    internal val stage: PageStage
    internal val cards: CardLayer
    internal val veil: View
    internal val catcher: View
    internal val bar: BarView
    internal val flightLayer: FrameLayout
    internal val flightCards: CardLayer
    internal val chrome: FrameLayout get() = view.chrome

    internal val motion: BarMotion
    internal val look: PageLook
    internal val flights: Flights
    internal val swipes: Swipes
    internal val switching: Switching
    internal val panels: Panels
    private val menus: PageMenus
    private val downloads: WindowDownloads
    private val find: FindBar
    private val refresh: PullToRefresh
    internal val extensions: WindowExtensions
    private val tips: Tips
    private val back = WindowBack(this)

    internal var mode = Mode.BROWSING
        set(value) {
            if (field == value) return
            field = value
            if (value == Mode.SWITCHER) endRehearsal()
            view.keepsFocus = value == Mode.SEARCH
            workspace.engine.setDialogsAllowed(value == Mode.BROWSING)
            if (value != Mode.BROWSING) hideAppToast()
            endUndo()
            fadeLogo()
            downloads.place()
            updateBack()
        }

    internal val tab: Tab? get() = workspace.state.value.selectedTab

    /** No page is open: the backdrop with the logo fills the window. */
    internal var isHome = false
        private set
    internal val showsWebPage: Boolean get() = stage.showsPage
    internal val isNight: Boolean get() = activity.isNight

    /** The tab whose web page is in front. */
    private val frontTab: Tab?
        get() = tab?.takeIf { mode == Mode.BROWSING && showsWebPage && voice == null && !find.isVisible }

    /** The same while the person only reads it, with the whole bar under it and no button where a tip would stand. */
    private val tippedTab: Tab?
        get() = frontTab?.takeIf {
            canAct && !panels.isOpen && !flights.isActive && toast?.isAttachedToWindow != true && view.edges.keyboard == 0 &&
                motion.hidden == 0f && !extensions.storeButton.isVisible && it.url.startsWith("http", ignoreCase = true)
        }

    /** The whole bar's height. */
    internal var barHeight = 0
        private set
    internal val barTop: Float get() = (view.height - barHeight).toFloat()

    /** Nothing else has the window: a sheet, the assistant, a page's full screen or a card on its way. */
    internal val canAct: Boolean get() = !view.isCovered && voice == null && !isFullscreen && !swipes.isActive

    internal var isFullscreen = false
        private set
    private var voice: VoiceAssistantView? = null

    init {
        activity.enableEdgeToEdge()
        // The bar's own material is behind the system's buttons.
        activity.window.isNavigationBarContrastEnforced = false
        // Android 10 tells a window the keyboard's height only in this mode. The window keeps its size all the same.
        @Suppress("DEPRECATION")
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
            activity.window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
        }
        view = if (folds == null) WindowView(activity) else WindowView(activity, folds)
        backdrop = View(activity).apply { background = AppBackdrop() }
        behind = CardLayer(activity)
        shade = black()
        logo = HomeLogo(activity).apply { checkId = "browser.homeLogo" }
        stage = PageStage(activity, workspace.engine.view)
        cards = CardLayer(activity)
        veil = black()
        catcher = View(activity).apply {
            isVisible = false
            checkId = "browser.dismissPanel"
            themed { contentDescription = activity.getString(R.string.oa_close) }
        }
        bar = BarView(activity, view.content)
        flightLayer = FrameLayout(activity)
        flightCards = CardLayer(activity)
        view.content.setBackgroundColor(BASE)
        for (child in listOf(backdrop, behind, shade, logo, stage, cards, veil)) view.content.addView(child, frame())
        chrome.clipChildren = false
        chrome.addView(catcher, frame())
        view.catcher = catcher
        chrome.addView(bar, frame(height = 0, gravity = Gravity.BOTTOM))
        chrome.addView(flightLayer, frame())
        chrome.addView(flightCards, frame())

        // Each needs the ones before it.
        menus = PageMenus(this)
        downloads = WindowDownloads(this)
        motion = BarMotion(bar, object : BarHost {
            override val engine get() = workspace.engine
            override val stage get() = this@BrowserWindow.stage
            override val isBrowsing get() = mode == Mode.BROWSING
            override val isBarTaken get() = panels.isOpen
            override val showsWebPage get() = this@BrowserWindow.showsWebPage
            override val collapsesBar get() = this@BrowserWindow.collapsesBar

            override fun barMoved(height: Int) = this@BrowserWindow.barMoved(height)
        })
        look = PageLook(this)
        flights = Flights(this)
        swipes = Swipes(this)
        switching = Switching(this)
        panels = Panels(this)
        find = FindBar(activity, this)
        chrome.addView(find, frame(height = WRAP, gravity = Gravity.BOTTOM))
        refresh = PullToRefresh(stage.refresh, workspace.engine::setPullOffset, workspace::reload)
        Prompts(activity, workspace)
        extensions = WindowExtensions(activity, this, bar.more) { frontTab }
        chrome.addView(extensions.storeButton, chrome.indexOfChild(bar), frame(WRAP, WRAP, Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL))
        tips = Tips(services.settings.preferences, chrome, bar) { tippedTab?.id }

        wireBar()
        wirePage()
        view.shellBack = back
        view.onKey = ::onKey
        view.onOverlays = {
            look.updateIcons()
            allowMiniPlayer()
            planNews()
            if (!view.hasOverlays) afterOverlays?.let {
                afterOverlays = null
                view.post(it)
            }
        }
        view.onEdges(chrome, ::edgesChanged)
        view.addOnLayoutChangeListener { _, left, top, right, bottom, oldLeft, oldTop, oldRight, oldBottom ->
            if (right - left != oldRight - oldLeft || bottom - top != oldBottom - oldTop) view.post(::sizeChanged)
        }
        // Whatever opens the next tab, a link in the page or another app, this one's picture is of how it was left.
        workspace.onLeaving = { if (mode == Mode.BROWSING) capture(it) }
        follow()
    }

    private fun black() = View(activity).apply {
        setBackgroundColor(Color.BLACK)
        alpha = 0f
        isVisible = false
    }

    private fun wireBar() {
        bar.drag = swipes
        bar.onExpand = motion::expand
        bar.newTab.setOnClickListener { newTab() }
        bar.tabStack.setOnClickListener { switching.open() }
        bar.more.setOnClickListener { panels.openMenu() }
        bar.address.setOnClickListener { if (mode == Mode.BROWSING) panels.editAddress() }
        bar.reload.setOnClickListener { workspace.reloadOrStop() }
        bar.onHold(bar.address) { menus.showAddress(bar.address) }
        bar.spaces.setOnClickListener { show(ShellScreen.Spaces) }
        bar.settings.setOnClickListener { show(ShellScreen.Settings) }
        bar.onHold(bar.newTab) { if (mode == Mode.BROWSING) startVoice() }
        bar.onHold(bar.more) { tab?.let { menus.share(it.url, it.title) } }
        bar.onHold(bar.tabStack) { show(ShellScreen.Spaces) }
        bar.themed {
            bar.refreshTexts()
            stage.loadError.refreshTexts()
            panels.refreshTheme()
            look.update()
        }
    }

    private fun wirePage() {
        chooseSites()
        workspace.listener = object : Workspace.Listener {
            override fun onPageOpensTab() {
                val tab = tab ?: return
                // The link's menu, which may have asked for the tab, is still on its way out.
                val canFly = mode == Mode.BROWSING && canAct && !panels.isOpen && showsWebPage
                if (!canFly) return
                val taken = pictureNow(tab)
                taken?.let { keep(tab, it) }
                flights.intoStack(taken ?: lastPicture(tab))
            }

            override fun onTabOpensInBackground() {
                bar.tabStack.fanOutBack()
                Haptics.light(bar)
            }

            override fun onLongPress(hit: PageHit) {
                if (mode == Mode.BROWSING && canAct) menus.show(hit)
            }

            override fun onExtensionSettings(id: String?) = show(ShellScreen.Extensions(id))

            override fun onPasswordField() = offerPasswordManager()

            override fun onPasskeyRefused() = explainPasskey()

            override fun onAppLink(pageId: String, app: String, open: () -> Unit) = offerApp(pageId, app, open)

            override fun onFullscreen(pageId: String, isFullscreen: Boolean) = setFullscreen(isFullscreen)

            override fun onScroll(pageId: String, scroll: PageScroll) {
                motion.scrolled(scroll)
                look.scrolled(scroll.offset)
            }

            override fun onBar(pageId: String, down: Int) = motion.carried(down)

            override fun onPull(pageId: String, distance: Float, released: Boolean) =
                refresh.pull(distance, released, tab?.page?.backgroundColor?.let(::isDark) ?: isNight)
        }
        stage.onTouchEnd = {
            motion.touchEnded()
            look.touched()
            chooseBar()
        }
        stage.pinch = object : PageStage.Pinch {
            override fun prepare() {
                tab?.takeIf { mode == Mode.BROWSING && isPageAtRest(it) }?.let { picture(it) {} }
            }

            override val isFree get() = !showsWebPage || tab?.let { workspace.engine.leavesPinch(it.pageId) } != false

            override fun begin(x: Float, y: Float): Boolean {
                val tab = tab ?: return false
                return mode == Mode.BROWSING && isPageAtRest(tab) && switching.beginPinch(x, y)
            }

            private fun isPageAtRest(tab: Tab) =
                !showsWebPage || !tab.page.forbidsZoom && !workspace.engine.isZoomedIn(tab.pageId)

            override fun move(scale: Float, x: Float, y: Float) = switching.pinch(scale, x, y)

            override fun end(isCancelled: Boolean) = switching.endPinch(isCancelled)
        }
        find.onClosed = {
            bar.isVisible = true
            downloads.place()
            updateBack()
        }
    }

    private fun follow() {
        // Not at once: the window is still being made.
        val scope = activity.lifecycleScope
        scope.launch(Dispatchers.Main) { workspace.state.collect { render() } }
        scope.launch(Dispatchers.Main) {
            services.thumbnails.changes.collect { id ->
                val stack = stackTabs()
                if (id == stack.front?.id || id == stack.back?.id) updateStack()
                if (id == tab?.id) look.update()
            }
        }
        scope.launch(Dispatchers.Main) { services.updates.available.collect { planNews() } }
        scope.launch(Dispatchers.Main) { services.settings.desktopUnfolded.flow.collect { chooseSites() } }
        scope.launch(Dispatchers.Main) { services.sites.bars.collect { chooseBar() } }
        scope.launch(Dispatchers.Main) { services.settings.hidesBottomBar.flow.collect { edgesChanged(view.edges) } }
        chooseBlur()
        scope.launch(Dispatchers.Main) { services.settings.blursUnderBars.flow.collect { chooseBlur() } }
        scope.launch(Dispatchers.Main) { services.settings.barStyle.flow.collect { chooseBarStyle() } }
        activity.lifecycle.addObserver(LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_PAUSE -> {
                    find.close()
                    if (mode == Mode.BROWSING) capture()
                }
                Lifecycle.Event.ON_RESUME -> {
                    panels.resumed()
                    planNews()
                }
                Lifecycle.Event.ON_STOP -> panels.forgetText()
                Lifecycle.Event.ON_DESTROY -> endRehearsal()
                else -> {}
            }
        })
    }

    // Following the workspace

    private var renderedId: String? = null
    private var wasLoading = false
    private var openedLinks = 0
    private var showsSessionError = false
    private var shownErrorCount = workspace.state.value.navigationErrorCount
    private var didOpenSearch = false

    /** Tabs another app opened: Back past their first page closes them. */
    internal val fromApps = HashSet<String>()

    /** Brings the window up to date. Safe to call at any time; the state's own changes do it too. */
    internal fun render() {
        val state = workspace.state.value
        val tab = state.selectedTab
        if (renderedId != tab?.id) {
            renderedId = tab?.id
            wasLoading = false
            swipes.uncover()
            refresh.reset()
            motion.reset()
            look.shown(tab)
            endFullscreen()
        }
        chooseBar()
        updateRecents()
        allowMiniPlayer()
        if (state.isReady) updatePictures(state)
        if (tab != null) {
            if (tab.page.isLoading) look.loading(tab)
            if (wasLoading && !tab.page.isLoading) loaded(tab)
            wasLoading = tab.page.isLoading
        }
        val error = tab?.page?.error
        bar.loadingLine.update(tab?.pageId, tab?.page?.isLoading == true, tab?.page?.progress ?: 0f)
        val isInsecure = error == null && tab?.url?.startsWith("http://", ignoreCase = true) == true
        bar.more.showsInsecure = isInsecure
        bar.setAddress(tab?.url?.let(PageCommands::displayAddress).orEmpty(), isInsecure, tab?.page?.isLoading == true)
        services.favicons.request(state, workspace.engine)
        updateStack()
        updateStage(state, tab)
        look.update()
        updateErrors(state)
        if (openedLinks != state.openedLinkCount) {
            openedLinks = state.openedLinkCount
            didOpenSearch = true
            tab?.let { fromApps += it.id }
            showPage()
        }
        if (state.isReady) opened(tab)
        planNews()
    }

    private var picturedIds = emptySet<String>()

    /** A tab's picture goes with it, whoever closed it. */
    private fun updatePictures(state: WorkspaceState) {
        val ids = state.tabs.mapTo(HashSet()) { it.id }
        services.thumbnails.keepOnly(ids)
        if (ids == picturedIds) return
        services.thumbnails.forget(picturedIds - ids)
        picturedIds = ids
    }

    /** Not while a private tab is merely open: before Android 13 that would forbid screenshots of every page. */
    internal fun updateRecents() {
        val state = workspace.state.value
        val showsPrivate = state.selectedTab?.isPrivate == true ||
            mode == Mode.SWITCHER && state.tabs.any { it.isPrivate } || panels.isPrivateSearch
        hideInRecents(showsPrivate)
    }

    private var isHiddenInRecents = false

    /** The system's list of recent apps shows no picture of anything private. Before Android 13 that also stops screenshots. */
    private fun hideInRecents(isHidden: Boolean) {
        if (isHidden == isHiddenInRecents) return
        isHiddenInRecents = isHidden
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) return activity.setRecentsScreenshotEnabled(!isHidden)
        activity.window.setFlags(if (isHidden) FLAG_SECURE else 0, FLAG_SECURE)
    }

    private fun loaded(tab: Tab) {
        swipes.pageLoaded(tab.id)
        // A page that finished loading is worth a fresh picture.
        view.postDelayed({ if (this.tab?.id == tab.id && mode == Mode.BROWSING) capture() }, 600)
        tips.pageLoaded()
        rehearse()
    }

    private var rehearsal: Rehearsal? = null

    /** Once in a process, when its first page has loaded: the first way into the switcher is then as quick as the next. */
    private fun rehearse() {
        if (isRehearsed || Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE) return
        isRehearsed = true
        rehearsal = Rehearsal(view, SwitcherScenes(activity).all) {
            mode != Mode.SWITCHER && !stage.isTouched && view.hasWindowFocus()
        }.also { it.start() }
    }

    private fun endRehearsal() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) rehearsal?.end()
    }

    private fun updateStage(state: WorkspaceState, tab: Tab?) {
        if (passwordToast != null && tab?.url != passwordPage) {
            passwordToast?.hide()
            passwordToast = null
        }
        if (tab?.pageId != appLink?.first) hideAppToast()
        endUndo()
        val error = tab?.page?.error
        val isBlank = tab == null || tab.isBlank
        val home = state.isReady && error == null && isBlank
        showChat(state, tab)
        stage.showsPage = state.isReady && error == null && !isBlank && tab.chatId == null
        stage.loadError.isVisible = state.isReady && error != null
        error?.let { stage.loadError.setError(it, tab.page.url) }
        if (home != isHome) {
            isHome = home
            if (mode == Mode.BROWSING) motion.show()
        }
        if (mode != Mode.SWITCHER) bar.setSwitcherShare(if (home) 1f else 0f, keepsMaterial = true)
        updateBackdrop()
    }

    /** Around the page as search's card: [BASE] turns light with search until the page is whole again. */
    internal var hasLightBase = false
        set(value) {
            if (field == value) return
            field = value
            view.content.setBackgroundColor(if (value) LIGHT_BASE else BASE)
            updateBackdrop()
            look.updateIcons()
        }

    /** What shows behind the bar: the page, or the backdrop while there is none or it is a card on its way. */
    internal fun updateBackdrop() {
        val isSwitching = switching.isOpen && switching.landingId == null
        backdrop.isVisible = isHome || swipes.isActive || flights.isActive && !hasLightBase
        logo.isVisible = isHome && !swipes.isActive
        val isHidden = isHome || swipes.isActive || flights.hidesPage || isSwitching
        stage.visibility = if (isHidden) View.INVISIBLE else View.VISIBLE
    }

    private fun fadeLogo() {
        val target = if (mode == Mode.BROWSING) 1f else 0f
        val from = logo.alpha
        animate(if (target == 0f) 0.15f else 0.25f) { logo.alpha = from + (target - from) * it }
    }

    private val restoring = Runnable {
        if (!workspace.state.value.isReady) showsRestoring = true
        updateErrors(workspace.state.value)
    }
    private var showsRestoring = false

    private fun updateErrors(state: WorkspaceState) {
        val notice = stage.notice
        if (!state.isReady) {
            if (state.sessionError == null && !showsRestoring) {
                view.removeCallbacks(restoring)
                view.postDelayed(restoring, 1000)
                return
            }
            val message = state.sessionError ?: activity.getString(R.string.oa_restoring_this_windows_session)
            return notice.show(R.string.oa_opening_your_tabs, message, R.string.oa_retry.takeIf { state.sessionError != null }) {
                activity.lifecycleScope.launch { workspace.restore() }
            }
        }
        notice.isVisible = false
        val hasSessionError = state.sessionError != null
        if (hasSessionError != showsSessionError) {
            showsSessionError = hasSessionError
            if (hasSessionError) showUnsaved()
        }
        if (state.navigationErrorCount == shownErrorCount) return
        shownErrorCount = state.navigationErrorCount
        state.navigationError?.let { toast(it, "exclamationmark.triangle") }
    }

    /** The page stays in use while its changes wait; the toast comes again when Retry fails too. */
    private fun showUnsaved() {
        val retry = ToastAction(activity.getString(R.string.oa_retry)) {
            activity.lifecycleScope.launch { if (!workspace.retryPersistence()) showUnsaved() }
        }
        toast(activity.getString(R.string.oa_changes_could_not_be_saved), "exclamationmark.triangle", retry)
    }

    // The tab stack

    internal class StackTabs(val front: Tab?, val back: Tab?)

    /** The two tabs before the open one in the switcher's order. */
    internal fun stackTabs(): StackTabs {
        val state = workspace.state.value
        val others = state.switcherTabs.filter { it.id != state.selectedTabId }
        return StackTabs(others.lastOrNull(), others.getOrNull(others.size - 2))
    }

    private fun updateStack() {
        val stack = stackTabs()
        ViewCompat.setStateDescription(bar.tabStack, workspace.state.value.switcherTabs.size.toString())
        bar.tabStack.setPictures(stack.front?.let(::lastPicture), stack.back?.let(::lastPicture))
    }

    internal fun stackCard(slot: Int): StackPose {
        val stack = bar.tabStack
        val pose = stack.pose(slot)
        return StackPose(pose.x + bar.left + stack.left, pose.y + barTop + stack.top, pose.width, pose.height, pose.angle, pose.radius)
    }

    internal fun geometry() = SwipeGeometry(
        view.width.toFloat(), view.height.toFloat(), view.edges.bars.top.toFloat(), barTop, view.resources.displayMetrics.density,
        stackCard(0), stackCard(1),
    )

    // Pictures

    internal fun lastPicture(tab: Tab): Bitmap? = services.thumbnails.image(tab.id)

    private val thumbnailWidth: Int get() = (view.width * 0.66f).roundToInt()

    /** A page's picture on its way or just here. */
    private class Taking(val tabId: String, val width: Int, val scroll: Int) {
        private val since = SystemClock.uptimeMillis()
        private var waiting: MutableList<(Bitmap?) -> Unit>? = ArrayList()
        var picture: Bitmap? = null
            private set

        /** One that took too long is no use to who waited, and is to who asks next. */
        fun end(picture: Bitmap?) {
            if (picture != null) this.picture = picture
            waiting?.also { waiting = null }?.forEach { it(picture) }
        }

        fun isOf(tabId: String, width: Int, scroll: Int) =
            this.tabId == tabId && this.width == width && this.scroll == scroll &&
                (waiting != null || picture != null) && SystemClock.uptimeMillis() - since < FRESH

        fun whenDone(run: (Bitmap?) -> Unit) {
            waiting?.add(run) ?: run(picture)
        }
    }

    private var taking: Taking? = null

    /**
     * The open tab as it shows now, as wide as the window; null when the engine has none within a few frames. A finger that
     * comes down on the bar has one taken, and whatever it does next gets that one.
     */
    internal fun picture(tab: Tab, completion: (Bitmap?) -> Unit) {
        if (view.width == 0) return completion(null)
        drawn(tab)?.let { return completion(draw(it, 1f)) }
        if (!showsWebPage) return completion(null)
        val scroll = workspace.engine.scrollOffset(tab.pageId)
        taking?.takeIf { it.isOf(tab.id, view.width, scroll) }?.let { return it.whenDone(completion) }
        val taking = Taking(tab.id, view.width, scroll)
        this.taking = taking
        taking.whenDone(completion)
        workspace.picture(tab.id, view.width) { picture ->
            // Its first frame as a card would wait for the graphics processor to get it.
            picture?.prepareToDraw()
            taking.end(picture)
        }
        view.postDelayed({ taking.end(null) }, 100)
        // It is as large as the window.
        view.postDelayed({ if (this.taking === taking) this.taking = null }, FRESH)
    }

    /** The same at once, for a page that is about to give way: the one just taken, or else one the main thread waits for. */
    internal fun pictureNow(tab: Tab): Bitmap? {
        if (view.width == 0) return null
        drawn(tab)?.let { return draw(it, 1f) }
        if (!showsWebPage) return null
        taking?.takeIf { it.isOf(tab.id, view.width, workspace.engine.scrollOffset(tab.pageId)) }?.picture?.let { return it }
        var picture: Bitmap? = null
        workspace.snapshot(tab.id, null, view.width) { picture = it }
        return picture
    }

    /** What stands in the page's place, when it is a view of ours. */
    private fun drawn(tab: Tab): View? =
        tab.chatId?.let(chats::get) ?: stage.loadError.takeIf { it.isVisible && tab.id == this.tab?.id }

    private fun draw(source: View, scale: Float): Bitmap? {
        if (source.width == 0 || source.height == 0) return null
        val bitmap = createBitmap((source.width * scale).roundToInt(), (source.height * scale).roundToInt())
        Canvas(bitmap).apply { scale(scale, scale) }.let(source::draw)
        return bitmap
    }

    /** Takes the open tab's picture for the switcher and the stack, unless the page is a card just now. */
    internal fun capture(tab: Tab? = this.tab) {
        if (tab == null || !stage.isWhole || view.width == 0 || swipes.isActive || swipes.covers(tab.id) || tab.isBlank) return
        // A video filling the screen or the mini player's window is not the page.
        if (isFullscreen || activity.isInPictureInPictureMode) return
        val source = drawn(tab)
        if (source != null) draw(source, 0.66f)?.let { services.thumbnails.store(tab.id, it, persists = false) }
        else if (tab.page.error == null) services.thumbnails.capture(tab, workspace, thumbnailWidth)
    }

    /** A page still loading shows less than its last picture, but more than none. */
    internal fun captureUnlessLoading() {
        val tab = tab ?: return
        if (!tab.page.isLoading || services.thumbnails.image(tab.id) == null) capture(tab)
    }

    /** A full picture just taken for a flight serves as the tab's. */
    internal fun keep(tab: Tab, picture: Bitmap) {
        services.thumbnails.keep(tab.id, picture, thumbnailWidth, persists = !tab.isPrivate && tab.chatId == null)
    }

    /** Under a tab's picture, where it has none. */
    internal fun pageColor(tab: Tab?, id: String): Int = when {
        tab?.chatId != null -> CHAT
        tab?.isBlank == true -> BASE
        else -> tab?.page?.statusColor ?: if (look.isTopDark(id) ?: isNight) Color.BLACK else Color.WHITE
    }

    // The page as a card behind search

    /** [share] 0 is the whole page, 1 the card above search; [lift] is how far a finger holds the panel past its place. */
    internal fun placeCard(share: Float, lift: Float, shift: Float = 0f) {
        val pose = CardShape.of(view.width.toFloat(), view.height.toFloat(), view.edges.bars.top.toFloat(), view.dp(1f), share, lift)
        stage.setCard(pose.scale, shift, pose.y - view.height / 2f, pose.radius, pose.cut)
        if (flights.isActive) return
        stage.dim = 0.2f * share.coerceIn(0f, 1f)
    }

    /** The same card for a picture of the page. */
    internal fun cardPose(into: CardPose, share: Float, lift: Float) {
        val pose = CardShape.of(view.width.toFloat(), view.height.toFloat(), view.edges.bars.top.toFloat(), view.dp(1f), share, lift)
        into.content(0f, pose.cut, view.width.toFloat(), view.height - pose.cut)
            .place(view.width / 2f, pose.y + pose.cut / 2 * pose.scale, pose.scale, radius = pose.radius)
    }

    // Layout

    private fun edgesChanged(edges: WindowEdges) {
        val density = view.resources.displayMetrics.density
        val bottom = edges.bars.bottom / density
        val gestures = edges.gestures.bottom / density
        bar.isLow = view.height > 0 && view.height / density < BarView.LOW_WINDOW
        val floats = bar.isFloating
        val open = if (floats) FloatingBarLayout.height(bottom, gestures) else BarView.height(bottom, gestures, isCollapsed = false, bar.isLow)
        val height = (open * density).roundToInt()
        if (height != barHeight) {
            barHeight = height
            bar.layoutParams = frame(height = height, gravity = Gravity.BOTTOM)
            for (chat in chats.values) chat.barHeight = height
        }
        bar.sideInsets = edges.bars.left to edges.bars.right
        val page = pageInsets(edges)
        val hides = services.settings.hidesBottomBar.value
        val vanishes = hides && !BarView.hasButtons(bottom)
        val strip = if (bar.hasAddress && !vanishes) FloatingBarLayout.collapsedHeight(bottom) else BarView.height(bottom, gestures, isCollapsed = true, hides = hides)
        val collapsed = (strip * density).roundToInt()
        bar.setRoom(bottom, (height - collapsed) / density, vanishes)
        workspace.engine.setInsetRange(page.copy(bottom = collapsed), page.copy(bottom = height))
        motion.setHeights(height, collapsed)
        find.translationY = -edges.keyboard.toFloat()
        if (view.width > 0) {
            val width = view.width.toFloat()
            bar.tabStack.setCrop(edges.bars.left / width, edges.bars.top / width, edges.bars.right / width)
        }
        placeAroundFold()
        panels.edgesChanged()
        raiseToast()
        look.updateIcons()
        planNews()
    }

    private fun chooseBlur() {
        val blurs = services.settings.blursUnderBars.value
        bar.blursPage = blurs
        // Before Android 12 the system blurs nothing, and the clock would not read on a sharp page.
        workspace.engine.reachesBehindTop = blurs && workspace.engine.canReachBehindTop && GlassLevel.best <= GlassLevel.BLUR
        look.update()
    }

    private fun chooseBarStyle() {
        val style = BarStyle.of(services.settings.barStyle.value)
        if (style == bar.style) return
        panels.closeInstantly()
        motion.show()
        bar.style = style
        edgesChanged(view.edges)
        look.update()
    }

    private fun pageInsets(edges: WindowEdges): PageInsets =
        if (isFullscreen) PageInsets() else PageInsets(edges.bars.left, edges.bars.top, edges.bars.right, 0)

    private fun barMoved(height: Int) {
        workspace.engine.setInsets(if (isFullscreen) PageInsets() else pageInsets(view.edges).copy(bottom = height))
        stage.setBarRoom(if (isFullscreen) 0 else height)
        downloads.place()
        extensions.place(max(height, view.edges.bars.bottom))
    }

    internal fun panelMoved() = downloads.place()

    private fun chooseSites() = workspace.engine.chooseSites(activity, services.settings)

    private fun sizeChanged() {
        chooseSites()
        swipes.abandon()
        if (!flights.isActive && !panels.isOpen) stage.setCard(1f)
        edgesChanged(view.edges)
        panels.sizeChanged()
        look.update()
        // A picture of a wide window does for a card of a tall one only until the page has its new shape.
        view.removeCallbacks(captureResized)
        view.postDelayed(captureResized, 800)
    }

    private val captureResized = Runnable { if (mode == Mode.BROWSING) captureUnlessLoading() }

    /** On a half-open device what stands in the middle keeps to the half before the fold, and New Tab off it. */
    private fun placeAroundFold() {
        val edges = view.edges
        val bars = edges.bars
        val lying = edges.fold.takeIf { edges.spine == null }
        bar.hinge = edges.spine?.run { left..right }
        val shift = edges.columnShift(view.width)
        downloads.place(shift)
        extensions.storeButton.translationX = shift
        val end = edges.columnEnd(view.width)
        val bottom = if (lying != null) max(view.height - lying.top, barHeight) else barHeight
        val page = pageInsets(edges)
        stage.setInsets(page.left, page.top, page.right, Rect(bars.left, bars.top, view.width - end, bottom))
        val middle = if (edges.spine != null) end / 2f else view.width / 2f
        logo.place(middle, if (lying != null) lying.top / 2f else view.height / 2f)
    }

    private fun setFullscreen(isOn: Boolean) {
        if (isFullscreen == isOn) return
        isFullscreen = isOn
        if (isOn) {
            panels.closeInstantly()
            find.close()
        }
        chrome.isVisible = !isOn
        chooseSystemBars()
        val flag = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
        if (isOn) activity.window.addFlags(flag) else activity.window.clearFlags(flag)
        edgesChanged(view.edges)
    }

    /** The page alone in full screen. */
    private fun chooseSystemBars() {
        val controller = WindowInsetsControllerCompat(activity.window, view)
        val bars = WindowInsetsCompat.Type.systemBars()
        // Only with bars hidden: Android 10 takes it for a full screen by itself.
        controller.systemBarsBehavior =
            if (isFullscreen) WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            else WindowInsetsControllerCompat.BEHAVIOR_DEFAULT
        if (isFullscreen) controller.hide(bars) else controller.show(bars)
    }

    private fun endFullscreen() {
        if (isFullscreen && !workspace.engine.exitFullscreen()) setFullscreen(false)
    }

    /** Whether the open page's site lets the bar shrink, and a screen reader does not need it whole. */
    private val collapsesBar: Boolean
        get() = tab?.let { services.sites.collapsesBar(it.url) } == true && !activity.isExploredByTouch

    private fun chooseBar() = workspace.engine.setBarCollapses(collapsesBar)

    // Chats

    private val chats = HashMap<String, ChatView>()
    private var shownChat: ChatView? = null
    private var question: Pair<String, String>? = null

    private fun showChat(state: WorkspaceState, tab: Tab?) {
        if (chats.isNotEmpty()) {
            val open = state.tabs.mapNotNullTo(HashSet()) { it.chatId }
            for (id in chats.keys - open) {
                chats.remove(id)
                services.ai.chats.forget(id)
            }
        }
        val id = tab?.chatId
        if (shownChat?.chatId == id) return
        shownChat?.onHide()
        val chat = id?.let { chats.getOrPut(it) { ChatView(activity, this, it) } }
        chat?.barHeight = barHeight
        shownChat = chat
        stage.showChat(chat)
        question?.takeIf { it.first == id }?.let {
            question = null
            chat?.ask(it.second)
        }
    }

    internal fun openChat(id: String?, question: String?) {
        val chatId = id ?: UUID.randomUUID().toString()
        question?.let { this.question = chatId to it }
        workspace.openChat(chatId)
        render()
    }

    // The voice assistant

    private fun startVoice() {
        if (voice != null || view.isCovered) return
        panels.closeInstantly()
        val assistant = VoiceAssistantView(activity, this)
        voice = assistant
        chrome.addView(assistant, frame())
        assistant.onFinished = ::voiceEnded
        assistant.start(tab?.takeUnless { it.isBlank })
        fadeBar(0f)
        updateBack()
    }

    private fun dismissVoice() {
        voice?.dismiss()
        voiceEnded()
    }

    private fun voiceEnded() {
        if (voice == null) return
        voice = null
        fadeBar(1f)
        updateBack()
    }

    private fun fadeBar(alpha: Float) {
        val from = bar.alpha
        animate(0.2f) { bar.alpha = from + (alpha - from) * it }
    }

    // Back

    internal fun closeTopmost(): Boolean {
        when {
            isFullscreen -> endFullscreen()
            voice != null -> dismissVoice()
            panels.isUp -> panels.close()
            mode == Mode.SWITCHER -> switching.close()
            find.isVisible -> find.close()
            isFindingInPdf -> tab?.let { workspace.engine.findInPdf(it.pageId, isFinding = false) }
            else -> return false
        }
        return true
    }

    internal val hasSomethingOpen: Boolean
        get() = isFullscreen || voice != null || mode != Mode.BROWSING || find.isVisible || isFindingInPdf

    private val isFindingInPdf get() = tab?.page?.isFindingInPdf == true

    /** The small window would show a sheet or a panel in place of the video, and a private page to anyone near. */
    private fun allowMiniPlayer() {
        val isCovered = view.hasOverlays || voice != null || mode != Mode.BROWSING || find.isVisible
        workspace.engine.setMiniPlayerAllowed(!isCovered && tab?.isPrivate != true)
    }

    private fun updateBack() {
        back.update()
        extensions.update()
        allowMiniPlayer()
        updateRecents()
        planNews()
    }

    // Shell

    override fun open(url: String, isPrivate: Boolean) {
        showPage()
        val tab = tab
        if (tab?.isBlank == true && tab.isPrivate == isPrivate) workspace.submit(url)
        else workspace.openLink(url, inBackground = false, isPrivate)
        openedId = this.tab?.id
    }

    /** The tab a screen of the app opened last. */
    private var openedId: String? = null

    /** A sign-in outlives the activity and the process, and its page must still go at the end. */
    fun save(outState: Bundle) = outState.putString(OPENED_KEY, openedId)

    fun restore(savedState: Bundle) {
        openedId = savedState.getString(OPENED_KEY)
    }

    /** The server's web sign-in came back: its page goes, and the account shows how it went. */
    fun endSignIn() {
        tab?.id?.takeIf { it == openedId }?.let(workspace::closeTab)
        // Another browser had the page, and the account waited under it.
        if ((view.topOverlay as? Sheet)?.topScreen !is AccountScreen) show(ShellScreen.Account)
    }

    override fun openInBackground(url: String) = workspace.openLink(url, inBackground = true, tab?.isPrivate == true)

    override fun showPage() {
        view.closeForPage()
        dismissVoice()
        if (panels.isUp) panels.close()
        switching.closeInstantly()
    }

    internal fun closeFind() = find.close()

    private fun newTab() {
        panels.openSearch("", replacesPage = false)
    }

    override fun show(screen: ShellScreen) {
        when (screen) {
            is ShellScreen.Search -> {
                view.closeForPage()
                panels.openSearch(screen.text, replacesPage = !screen.isNewTab, screen.isPrivate)
            }
            ShellScreen.PageMenu -> panels.openMenu()
            ShellScreen.Find -> panels.close {
                tab?.takeIf { it.page.isPdf }?.let { return@close workspace.engine.findInPdf(it.pageId, isFinding = true) }
                bar.isVisible = false
                downloads.place()
                find.open(isDark = bar.isDark)
                updateBack()
            }
            ShellScreen.Tabs -> {
                showPage()
                switching.open()
            }
            ShellScreen.Spaces -> sheet(
                SpacesScreen(activity, this), origin = bar.sheetOrigin(bar.spaces) ?: bar.sheetOrigin(bar.tabStack),
            )
            ShellScreen.Archive -> sheet(ArchiveScreen(activity, this))
            ShellScreen.Downloads -> sheet(DownloadsScreen(activity, this))
            ShellScreen.Account -> sheet(AccountScreen(activity, this))
            ShellScreen.Settings -> sheet(SettingsScreen(activity, this), origin = bar.sheetOrigin(bar.settings))
            ShellScreen.Blocking -> panels.close { panels.openMenu(MenuCard.BLOCKING) }
            ShellScreen.Permissions -> panels.close { panels.openMenu(MenuCard.PERMISSIONS) }
            ShellScreen.ExtensionActions -> panels.close { panels.openMenu(MenuCard.EXTENSIONS) }
            ShellScreen.Summary -> panels.close { SummaryScreen(activity, this).show() }
            is ShellScreen.Answer -> panels.close { AnswerScreen(activity, this, screen.question).show() }
            is ShellScreen.Chat -> showChat(screen)
            ShellScreen.Voice -> startVoice()
            ShellScreen.Onboarding -> Onboarding.show(activity, this)
            is ShellScreen.Extensions -> workspace.extensions?.let { extensions ->
                val list = ExtensionsScreen(activity, this, extensions)
                // From the page menu Back leads to it; an extension's own page opens over Settings.
                if (screen.id == null && mode == Mode.PAGE_MENU) return sheet(list)
                val one = screen.id?.takeIf { id -> extensions.installed.value.any { it.id == id } }
                sheet(
                    SettingsScreen(activity, this), list,
                    *listOfNotNull(one?.let { ExtensionScreen(activity, this, extensions, it) }).toTypedArray(),
                )
            }
        }
    }

    /** [over]: the screens on [screen] from the start, the last one shown. */
    private fun sheet(screen: Screen, vararg over: Screen, origin: SheetOrigin? = null) {
        // The page menu is still there when Settings over it close.
        if (panels.isUp && mode != Mode.PAGE_MENU) panels.close()
        Sheet.show(activity, screen, over = over.asList(), origin = origin)
    }

    private fun showAppIcons() {
        if (panels.isUp) panels.close()
        AppIconScreen.show(activity)
    }

    private fun showChat(screen: ShellScreen.Chat) {
        val open = {
            showPage()
            openChat(screen.id, screen.question)
        }
        if (screen.question == null) open() else AiSetup.whenChatReady(activity, this, open)
    }

    private var toast: ToastView? = null

    /** Offers closed tabs back: stays over the switcher, and over the empty window when none is left. */
    private var undoToast: ToastView? = null

    override fun toast(text: String, symbol: String?, action: ToastAction?) {
        val new = ToastView(activity, text, symbol, action)
        show(new)
        undoToast = new.takeIf { action?.isUndo == true }
    }

    private fun endUndo() {
        if (mode == Mode.SWITCHER || tab?.isBlank != false) return
        undoToast?.hide()
        undoToast = null
    }

    private fun show(new: ToastView) {
        toast?.hide()
        toast = new
        val shift = view.edges.columnShift(view.width)
        view.top.addView(new, frame(WRAP, WRAP, Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL).apply {
            bottomMargin = toastBottom
            // Of the same width on both sides, as the window's own middle is the start.
            leftMargin = activity.dp(16) + abs(shift).roundToInt()
            rightMargin = leftMargin
        })
        new.translationX = shift
    }

    /** Above the bar, or the panel or keyboard that stands over it; a sheet hides those, so over one at its bottom. */
    private val toastBottom: Int
        get() {
            if (view.topOverlay is Sheet) return max(view.edges.bars.bottom, view.edges.keyboard) + activity.dp(24)
            val top = min(panels.top ?: barTop, (view.height - view.edges.keyboard).toFloat())
            return (view.height - top + activity.dp(24.5f)).roundToInt().coerceAtMost(max(view.height - activity.dp(120), 0))
        }

    /** A panel or the keyboard came up under the toast. */
    internal fun raiseToast() {
        toast?.takeIf { it.isAttachedToWindow }?.rise(toastBottom)
    }

    /** Speaks of the page's own field: it leaves together with the page. */
    private var passwordToast: ToastView? = null
    private var passwordPage: String? = null
    private val passwordHints = PasswordHintRules(services.settings.preferences)

    /** Nothing keeps the password about to be typed: says so once the keyboard is up, with the way to the system's choice. */
    private fun offerPasswordManager() {
        if (!PasswordManager.isAvailable(activity) || PasswordManager.isOn(activity)) return
        val pageId = tab?.pageId
        val url = tab?.url
        view.postDelayed({
            if (mode != Mode.BROWSING || !canAct || tab?.pageId != pageId || !passwordHints.claim()) return@postDelayed
            val turnOn = ToastAction(activity.getString(R.string.oa_browser_boost_turn_on)) { PasswordManager.choose(activity) }
            // Long enough to finish typing and still find the button.
            val text = activity.getString(R.string.oa_turn_on_a_password_manager_to_save_your_passwords)
            show(ToastView(activity, text, "lock.fill", turnOn, stay = 12_000))
            passwordToast = toast
            passwordPage = url
        }, 600)
    }

    /** The site only says that it did not work. */
    private fun explainPasskey() {
        if (mode != Mode.BROWSING || !canAct) return
        val text = activity.getString(R.string.oa_your_password_manager_offered_no_passkey_it_may_not_know_openarc_yet_sig)
        show(ToastView(activity, text, "lock.fill", action = null, stay = 9_000))
    }

    /** Leaves together with its page. */
    private var appToast: ToastView? = null

    /** The page and the app [appToast] speaks of. */
    private var appLink: Pair<String, String>? = null

    /** The link loads in the tab meanwhile. A redirect to the same app's other host keeps the toast that is up. */
    private fun offerApp(pageId: String, app: String, open: () -> Unit) {
        if (appLink == pageId to app && toast === appToast && appToast?.isAttachedToWindow == true) return
        val text = activity.getString(R.string.oa_open_this_page_in_arg, app)
        toast(text, "arrow.up.forward.app.fill", ToastAction(activity.getString(R.string.oa_open), run = open))
        appToast = toast
        appLink = pageId to app
    }

    private fun hideAppToast() {
        appToast?.hide()
        appToast = null
    }

    private var isNewsPlanned = false

    /** A new version of the app waits for a moment the person only browses. Each change of the window looks for one. */
    private fun planNews() {
        if (isNewsPlanned || !services.updates.hasNews) return
        isNewsPlanned = true
        view.postDelayed({
            isNewsPlanned = false
            tellNews()
        }, 1000)
    }

    private fun tellNews() {
        val isBusy = mode != Mode.BROWSING || !canAct || panels.isUp || flights.isActive || find.isVisible || view.edges.keyboard > 0 ||
            toast?.isAttachedToWindow == true || tab == null || tab?.isPrivate == true
        if (isBusy || !activity.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) return
        services.updates.claimNews() ?: return
        val download = ToastAction(activity.getString(R.string.oa_browser_password_update)) {
            Notifications.proceed(activity, services.updates.install)
        }
        val text = activity.getString(R.string.oa_browser_updates_ready_title)
        show(ToastView(activity, text, "arrow.down.circle.fill", download, stay = 12_000))
    }

    override fun share(url: String, title: String?, anchor: View?) = menus.share(url, title)

    override val pageFrame: Rect get() = Rect(0, 0, view.width, view.height)

    // What the activity passes on

    private var pendingLink: AppLink? = null
    private var pendingSearch: String? = null

    /** Waits until the last sheet is gone: search cannot rise before. */
    private var afterOverlays: (() -> Unit)? = null

    /** A link of the app's own: a widget's, a shortcut's or an icon chooser's. */
    fun open(link: AppLink) {
        pendingLink = link
        didOpenSearch = true
        opened(tab)
    }

    /** Words or an address from another app, in a new tab once the tabs are here. */
    fun search(text: String) {
        pendingSearch = text
        didOpenSearch = true
        opened(tab)
    }

    fun showDownloads() {
        didOpenSearch = true
        show(ShellScreen.Downloads)
    }

    /** The tabs are here: goes where a link asked, or opens search over them as the person set. */
    private fun opened(tab: Tab?) {
        if (!workspace.state.value.isReady) return
        pendingLink?.let { link ->
            pendingLink = null
            view.post { follow(link) }
        }
        pendingSearch?.let { text ->
            pendingSearch = null
            view.post {
                showPage()
                workspace.submitInNewTab(text)
            }
        }
        updateBack()
        if (didOpenSearch) return
        didOpenSearch = true
        val opensSearch = tab == null || tab.isBlank || services.settings.autoOpenKeyboard.value
        val isFirstLaunch = Onboarding.isNeeded(services.settings.preferences)
        if (!opensSearch && !isFirstLaunch) return
        val links = workspace.state.value.openedLinkCount
        // A link that launched the app may open right after the tabs.
        view.post {
            when {
                mode != Mode.BROWSING || !canAct || workspace.state.value.openedLinkCount != links -> {}
                isFirstLaunch -> Onboarding.show(activity, this) { if (opensSearch) newTab() }
                else -> newTab()
            }
        }
    }

    private fun follow(link: AppLink) {
        // Closing search to open it again would take the keyboard away, and search with it.
        if (link != AppLink.APP_ICON && panels.isSearchingInNewTab && !view.hasOverlays) {
            if (link == AppLink.VOICE_SEARCH) panels.dictate()
            return
        }
        showPage()
        afterOverlays = null
        if (link == AppLink.APP_ICON) return showAppIcons()
        val search = {
            newTab()
            if (link == AppLink.VOICE_SEARCH) panels.dictate()
        }
        if (view.hasOverlays) afterOverlays = search else search()
    }

    /** A hardware keyboard's Escape, and Ctrl with a letter. */
    private fun onKey(event: KeyEvent): Boolean {
        if (event.action != KeyEvent.ACTION_DOWN || event.repeatCount > 0) return false
        if (event.keyCode == KeyEvent.KEYCODE_ESCAPE) return closeTopmost()
        if (!event.hasModifiers(KeyEvent.META_CTRL_ON) || isFullscreen) return false
        when (event.keyCode) {
            KeyEvent.KEYCODE_F -> show(ShellScreen.Find)
            KeyEvent.KEYCODE_L -> if (mode == Mode.BROWSING) panels.editAddress()
            KeyEvent.KEYCODE_T -> newTab()
            KeyEvent.KEYCODE_W -> if (mode == Mode.BROWSING) tab?.let { workspace.closeTab(it.id) }
            KeyEvent.KEYCODE_R -> workspace.reload()
            else -> return false
        }
        return true
    }

    internal val opensHome: Boolean
        get() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && activity.isTaskRoot && activity.intent.action == Intent.ACTION_MAIN

    internal companion object {
        /** Behind everything. */
        const val BASE = 0xFF161625.toInt()
        private const val LIGHT_BASE = 0xFFE9E9F1.toInt()
        private const val CHAT = 0xFF1C1C1E.toInt()
        private const val OPENED_KEY = "BrowserWindow.opened"
        private var isRehearsed = false

        /** How long a page's picture serves who asks for another, in milliseconds: as long as a tap takes. */
        private const val FRESH = 400L
    }
}

internal val Context.isExploredByTouch: Boolean
    get() = getSystemService(AccessibilityManager::class.java).isTouchExplorationEnabled

/** A tablet's window asks for desktop sites, an unfolded phone's if the person wants them. */
internal fun PageEngine.chooseSites(activity: ComponentActivity, settings: Settings) {
    val size = activity.resources.configuration
    val isLarge = size.screenWidthDp >= 600 && size.screenHeightDp >= 480
    setDesktopSitesByDefault(isLarge && (!activity.isFoldable || settings.desktopUnfolded.value))
}

/** The page's shape while search is up: a card a little inside the window, without the status bar's strip at its top. */
internal class CardShape private constructor(val scale: Float, val y: Float, val radius: Float, val cut: Float) {
    companion object {
        private const val INSET = 10.5f

        fun of(width: Float, height: Float, safeTop: Float, dp: Float, share: Float, lift: Float): CardShape {
            val card = 1 - 2 * INSET * dp / width
            val part = share.coerceIn(0f, 1f)
            // Held above its place, the card shrinks further about its middle.
            val scale = max(1 - (1 - card) * part - lift * 0.045f / width, card * 0.85f)
            // The strip of the status bar stays where it is.
            val y = height / 2 + (safeTop * (1 - card) + height * card / 2 - height / 2) * part
            return CardShape(scale, y, 24 * dp * min(part * 4, 1f), safeTop * part)
        }
    }
}
