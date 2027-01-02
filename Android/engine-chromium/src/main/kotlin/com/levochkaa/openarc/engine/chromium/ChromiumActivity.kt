package com.levochkaa.openarc.engine.chromium

import android.content.Intent
import android.content.res.Configuration
import android.os.Build
import android.os.Bundle
import android.os.OutcomeReceiver
import android.util.Pair
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.WindowManager
import androidx.annotation.RequiresApi
import androidx.coordinatorlayout.widget.CoordinatorLayout
import androidx.core.view.children
import com.levochkaa.openarc.engine.PageDisplay
import org.chromium.base.supplier.OneshotSupplier
import org.chromium.chrome.browser.IntentHandler
import org.chromium.chrome.browser.LaunchIntentDispatcher
import org.chromium.chrome.browser.app.ChromeActivity
import org.chromium.chrome.browser.app.metrics.LaunchCauseMetrics
import org.chromium.chrome.browser.app.metrics.LaunchCauseMetrics.LaunchCause
import org.chromium.chrome.browser.app.tabmodel.AsyncTabParamsManagerSingleton
import org.chromium.chrome.browser.app.tabmodel.TabModelOrchestrator
import org.chromium.chrome.browser.browser_controls.TopControlsStacker
import org.chromium.chrome.browser.compositor.CompositorView
import org.chromium.chrome.browser.compositor.CompositorViewHolder
import org.chromium.chrome.browser.compositor.layouts.LayoutManagerImpl
import org.chromium.chrome.browser.flags.ActivityType
import org.chromium.chrome.browser.fullscreen.BrowserControlsManager
import org.chromium.chrome.browser.init.ActivityProfileProvider
import org.chromium.chrome.browser.profiles.ProfileProvider
import org.chromium.chrome.browser.tab.Tab
import org.chromium.chrome.browser.tab.TabDestroyStatus
import org.chromium.chrome.browser.tab.TabWebContentsDelegateAndroid
import org.chromium.chrome.browser.tabmodel.ChromeTabCreator
import org.chromium.chrome.browser.tabmodel.SupportedProfileType
import org.chromium.chrome.browser.tabmodel.TabCreator
import org.chromium.chrome.browser.ui.RootUiCoordinator
import org.chromium.chrome.browser.ui.appmenu.AppMenuPropertiesDelegate
import org.chromium.chrome.browser.ui.browser_window.BrowserWindowType

/**
 * A browser window over Chromium's own activity, which its tabs, extensions, dialogs and permissions expect. Chrome's
 * toolbar, menu, tab switcher and first run are left out; [createBrowserView] fills the window instead, with the pages'
 * view somewhere inside.
 */
abstract class ChromiumActivity : ChromeActivity() {
    protected abstract val engine: ChromiumEngine

    /** The window's pages. They take calls before Chromium's native side is up and load once it is. */
    val pages: ChromiumPageEngine by lazy { ChromiumPageEngine(engine, this) }

    internal val miniPlayer by lazy(LazyThreadSafetyMode.NONE) { MiniPlayer(this) }

    private var orchestrator: ChromiumTabs? = null

    /** The browser's view for the whole window; it places `pages.view`. */
    protected abstract fun createBrowserView(savedInstanceState: Bundle?): View

    /** How the window shows its pages, for the sites that ask. */
    open val pageDisplay: PageDisplay get() = PageDisplay.BROWSER

    /** True when the window has to open in another task; it has finished then. */
    protected open fun movesToOwnTask() = false

    /** The window goes away for good, its pages still there. */
    protected open fun onWindowDestroyed() = Unit

    // The window

    override fun maybeDispatchLaunchIntent(intent: Intent, savedInstanceState: Bundle?): Int =
        if (movesToOwnTask()) LaunchIntentDispatcher.Action.FINISH_ACTIVITY else LaunchIntentDispatcher.Action.CONTINUE

    override fun applyThemeOverlays() {
        super.applyThemeOverlays()
        theme.applyStyle(R.style.ThemeOverlay_OpenArc_LineHeight, true)
    }

    override fun createRootUiCoordinator(): RootUiCoordinator = createChromiumRootUi(
        mTabModelProfileSupplier, mBookmarkModelSupplier, mTabBookmarkerSupplier, mEdgeToEdgeControllerSupplier,
        chromeAndroidTaskSupplier, mBackPressManager,
    )

    override fun performPreInflationStartup() {
        CompositorView.setSurfaceManagerFactory(::TextureSurfaceManager)
        ChromiumDownloads.takeInterface()
        super.performPreInflationStartup()
    }

    override fun doLayoutInflation() {
        super.doLayoutInflation()
        val content = findViewById<ViewGroup>(android.R.id.content)
        // Chrome's layout keeps its place above the browser's, for the sheets and bars it shows itself.
        pages.attach(checkNotNull(content.descendant<CompositorViewHolder>()) { "Chrome's layout has no page view" })
        checkNotNull(content.descendant<CoordinatorLayout>()) { "Chrome's layout has no coordinator" }.removeOrphans()
        content.addView(createBrowserView(savedInstanceState), 0, ViewGroup.LayoutParams(MATCH_PARENT, MATCH_PARENT))
    }

    /**
     * Chromium asks for the rate of the screen that suits the page: on one with a video, the video's. It is the rate of the
     * whole window, whose bar and menus would move at 30 or 60 frames a second then, so the window keeps the fastest.
     */
    override fun onWindowAttributesChanged(params: WindowManager.LayoutParams) {
        if (params.preferredDisplayModeId != 0) fastestMode()?.let { params.preferredDisplayModeId = it }
        super.onWindowAttributesChanged(params)
    }

    private fun fastestMode(): Int? {
        val display = window.decorView.display ?: return null
        val size = display.mode.run { physicalWidth to physicalHeight }
        return display.supportedModes.filter { it.physicalWidth to it.physicalHeight == size }.maxByOrNull { it.refreshRate }?.modeId
    }

    internal val exclusiveAccess get() = mRootUiCoordinator?.exclusiveAccessManager

    override fun getActivityType() = ActivityType.TABBED

    override fun createLaunchCauseMetrics(): LaunchCauseMetrics = object : LaunchCauseMetrics(this) {
        override fun computeIntentLaunchCause() = LaunchCause.OTHER
    }

    /** Chrome's notification about a page, such as the one while it plays, leads back to its tab. */
    override fun onNewIntent(newIntent: Intent, oldIntent: Intent) {
        super.onNewIntent(newIntent, oldIntent)
        val tabId = IntentHandler.getBringTabToFrontId(newIntent)
        if (tabId != Tab.INVALID_TAB_ID) engine.pageEngines.any { it.show(tabId, from = this) }
    }

    override fun onUserLeaveHint() {
        super.onUserLeaveHint()
        if (!isFinishing) miniPlayer.leave()
    }

    override fun onPictureInPictureModeChanged(isSmall: Boolean, newConfig: Configuration) {
        super.onPictureInPictureModeChanged(isSmall, newConfig)
        miniPlayer.modeChanged(isSmall)
    }

    /**
     * Chromium asks for the whole screen when a video goes fullscreen. In the small window the video only fills that
     * window; Samsung's Android 16 would make it large again.
     */
    @RequiresApi(Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
    override fun requestFullscreenMode(request: Int, approvalCallback: OutcomeReceiver<Void?, Throwable>?) {
        if (isInPictureInPictureMode) approvalCallback?.onError(IllegalStateException("The window is small"))
        else super.requestFullscreenMode(request, approvalCallback)
    }

    @Deprecated("Android's own, still the one every start goes through")
    @Suppress("DEPRECATION")
    override fun startActivityForResult(intent: Intent, requestCode: Int, options: Bundle?) {
        miniPlayer.launches()
        super.startActivityForResult(intent, requestCode, options)
    }

    override fun createAppMenuPropertiesDelegate(): AppMenuPropertiesDelegate =
        throw UnsupportedOperationException("The browser has its own menu")

    override fun supportsAppMenu() = false

    override fun requiresFirstRunToBeCompleted(intent: Intent?) = false

    /** Dialogs lie over the whole window: Chrome's own place for a tab's dialog is under its toolbar. */
    override fun supportsTabModalDialogs() = false

    /** The browser draws behind the system's bars itself and says how their icons look. */
    override fun wrapContentWithEdgeToEdgeLayout() = false

    override fun hasStatusBarColor() = false

    override fun canColorStatusBarWithEdgeToEdgeHelper() = false

    override fun shouldDrawEdgeToEdgeOnCreate() = true

    /** The browser lays itself out again on each change, so no change starts it over. */
    override fun doRecreateActivity() = false

    override fun onNightModeStateChanged() = Unit

    // Tabs

    override fun createProfileProvider(): OneshotSupplier<ProfileProvider> = ActivityProfileProvider(lifecycleDispatcher)

    override fun createTabModelOrchestrator(): TabModelOrchestrator = ChromiumTabs().also { orchestrator = it }

    override fun createTabModels() {
        orchestrator?.create(this, profileProviderSupplier, checkNotNull(tabCreatorManagerSupplier))
    }

    override fun createTabCreators(): Pair<out TabCreator, out TabCreator> =
        Pair.create(createTabCreator(isPrivate = false), createTabCreator(isPrivate = true))

    private fun createTabCreator(isPrivate: Boolean): TabCreator {
        val delegates = ChromiumTabDelegates(this, pages)
        return ChromeTabCreator(
            this,
            windowAndroid,
            { delegates },
            profileProviderSupplier,
            isPrivate,
            AsyncTabParamsManagerSingleton.getInstance(),
            tabModelSelectorSupplier,
            compositorViewHolderSupplier,
        )
    }

    override fun destroyTabModels(): Int {
        onWindowDestroyed()
        pages.shutdown()
        return orchestrator?.destroy() ?: TabDestroyStatus.NO_SHUTDOWN
    }

    override fun initializeCompositor() {
        super.initializeCompositor()
        val tabs = checkNotNull(orchestrator)
        tabs.onNativeLibraryReady(checkNotNull(tabContentManagerSupplier.get()))
        val selector = checkNotNull(tabs.tabModelSelector)
        selector.selectModel(false)
        // The window extensions see.
        initializeChromeAndroidTask(BrowserWindowType.NORMAL, selector, SupportedProfileType.MIXED, null)
    }

    override fun finishNativeInitialization() {
        val holder = checkNotNull(compositorViewHolderSupplier.get())
        val layouts = LayoutManagerImpl(holder, findViewById(android.R.id.content), tabContentManagerSupplier)
        initializeCompositorContent(layouts, null, null)
        super.finishNativeInitialization()
        engine.onStarted(originalProfile)
        pages.start(tabModelSelector, chromeAndroidTaskSupplier)
    }

    /** Chrome's own code still passes it this way: its supplier is for other classes' views. */
    @Suppress("DEPRECATION")
    internal val chromeControls: BrowserControlsManager get() = browserControlsManager

    /** Chrome adds up here how high its top controls are, and sets that again whenever one of them changes. */
    internal val topControls: TopControlsStacker get() = mRootUiCoordinator.topControlsStacker

    internal fun createDelegate(tab: Tab, isPreview: () -> Boolean): TabWebContentsDelegateAndroid = ChromiumTabDelegate(
        tab, this, checkNotNull(tabCreatorManagerSupplier.get()), mRootUiCoordinator.exclusiveAccessManager, { snackbarManager }, isPreview,
    )

    /** The layout refuses views it has to place at another that is not there: the ones at Chrome's toolbar. */
    private fun CoordinatorLayout.removeOrphans() {
        children.toList().forEach { child ->
            val anchor = (child.layoutParams as CoordinatorLayout.LayoutParams).anchorId
            if (anchor != View.NO_ID && findViewById<View>(anchor) == null) removeView(child)
        }
    }

    private inline fun <reified T : View> ViewGroup.descendant(): T? = descendant(T::class.java)

    private fun <T : View> ViewGroup.descendant(type: Class<T>): T? {
        for (index in 0 until childCount) {
            val child = getChildAt(index)
            if (type.isInstance(child)) return type.cast(child)
            (child as? ViewGroup)?.descendant(type)?.let { return it }
        }
        return null
    }
}
