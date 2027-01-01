package com.levochkaa.openarc.engine.chromium

import android.app.Activity
import android.app.ActivityManager
import android.content.Context
import com.levochkaa.openarc.engine.PageDisplay
import com.levochkaa.openarc.engine.chromium.ChromiumPage.Navigation
import org.chromium.base.supplier.MonotonicObservableSupplier
import org.chromium.base.supplier.OneshotSupplier
import org.chromium.blink.mojom.DisplayMode
import org.chromium.chrome.browser.app.tab_activity_glue.ActivityTabWebContentsDelegateAndroid
import org.chromium.chrome.browser.app.tabmodel.AsyncTabParamsManagerSingleton
import org.chromium.chrome.browser.app.tabmodel.TabModelOrchestrator
import org.chromium.chrome.browser.app.tabwindow.TabWindowManagerSingleton
import org.chromium.chrome.browser.externalnav.ExternalNavigationDelegateImpl
import org.chromium.chrome.browser.flags.ActivityType
import org.chromium.chrome.browser.native_page.NativePageFactory
import org.chromium.chrome.browser.pdf.PdfInfo
import org.chromium.chrome.browser.profiles.ProfileProvider
import org.chromium.chrome.browser.tab.Tab
import org.chromium.chrome.browser.tab.TabDelegateFactory
import org.chromium.chrome.browser.tab_ui.TabContentManager
import org.chromium.chrome.browser.tabmodel.NextTabPolicy
import org.chromium.chrome.browser.tabmodel.SupportedProfileType
import org.chromium.chrome.browser.tabmodel.TabCreatorManager
import org.chromium.chrome.browser.tabmodel.TabModelSelectorImpl
import org.chromium.chrome.browser.tabmodel.TabModelType
import org.chromium.chrome.browser.ui.ExclusiveAccessManager
import org.chromium.chrome.browser.ui.messages.snackbar.SnackbarManager
import org.chromium.chrome.browser.ui.native_page.NativePage
import org.chromium.components.browser_ui.util.BrowserControlsVisibilityDelegate
import org.chromium.components.embedder_support.contextmenu.ChipDelegate
import org.chromium.components.embedder_support.contextmenu.ContextMenuNativeDelegate
import org.chromium.components.embedder_support.contextmenu.ContextMenuParams
import org.chromium.components.embedder_support.contextmenu.ContextMenuPopulator
import org.chromium.components.embedder_support.contextmenu.ContextMenuPopulatorFactory
import org.chromium.components.external_intents.ExternalNavigationDelegate
import org.chromium.components.external_intents.ExternalNavigationHandler
import org.chromium.components.external_intents.ExternalNavigationHandler.OverrideUrlLoadingResult
import org.chromium.components.external_intents.ExternalNavigationParams
import org.chromium.content_public.browser.RenderFrameHost
import org.chromium.ui.base.PageTransition
import org.chromium.ui.modelutil.MVCListAdapter.ModelList
import org.chromium.url.GURL

/** Chrome's model of a window's tabs, without the files Chrome keeps them in: the workspace remembers the tabs. */
internal class ChromiumTabs : TabModelOrchestrator() {
    fun create(
        activity: Activity,
        profileProviderSupplier: OneshotSupplier<ProfileProvider>,
        tabCreatorManagerSupplier: MonotonicObservableSupplier<TabCreatorManager>,
    ) {
        val selector = TabModelSelectorImpl(
            activity,
            null,
            profileProviderSupplier,
            { isPrivate -> checkNotNull(tabCreatorManagerSupplier.get()).getTabCreator(isPrivate) },
            { NextTabPolicy.HIERARCHICAL },
            AsyncTabParamsManagerSingleton.getInstance(),
            false,
            ActivityType.TABBED,
            null,
            TabModelType.STANDARD,
            false,
            SupportedProfileType.MIXED,
        )
        mTabModelSelector = selector
        TabWindowManagerSingleton.getInstance().registerCustomTabsTabModelSelector(activity.taskId, selector)
        markTabModelsInitialized()
    }

    override fun onNativeLibraryReady(tabContentManager: TabContentManager) {
        val selector = checkNotNull(mTabModelSelector)
        selector.onNativeLibraryReady(tabContentManager)
        // There is nothing of Chrome's to restore.
        selector.markTabStateInitialized()
    }

    override fun saveState() = Unit

    override fun destroyTabPersistentStore() = Unit
}

/** What a tab asks of its window. */
internal class ChromiumTabDelegates(private val activity: ChromiumActivity, private val pages: ChromiumPageEngine) :
    TabDelegateFactory {
    override fun createWebContentsDelegate(tab: Tab) = activity.createDelegate(tab) { pages.preview?.tab === tab }

    override fun createExternalNavigationHandler(tab: Tab): ExternalNavigationHandler =
        ChromiumNavigationHandler(ExternalNavigationDelegateImpl(tab), { pages.page(tab) }, { pages.preview?.takeIf { it.tab === tab } })

    override fun createContextMenuPopulatorFactory(tab: Tab): ContextMenuPopulatorFactory =
        LongPressReporter { pages.page(tab) }

    override fun createBrowserControlsVisibilityDelegate(tab: Tab): BrowserControlsVisibilityDelegate = pages.barRule

    /** The only page Chrome draws with its own views is a PDF ([PdfViewer] where its viewer does not work). */
    override fun createNativePage(url: String, candidatePage: NativePage?, tab: Tab, pdfInfo: PdfInfo?): NativePage? =
        NativePageFactory.createNativePageForCustomTab(
            url, candidatePage, tab, pdfInfo, activity.chromeControls, activity.tabModelSelector, activity,
        )

    override fun getTabModelType() = TabModelType.STANDARD

    override fun isCustomTab() = false

    override fun isTabInPwa() = false

    override fun isTabInBrowser() = true

    override fun isTabInPopup() = false
}

/** While [isPreview], the page opens no windows, downloads nothing and has no bars around it. */
internal class ChromiumTabDelegate(
    tab: Tab,
    private val activity: ChromiumActivity,
    creators: TabCreatorManager,
    access: ExclusiveAccessManager,
    snackbars: () -> SnackbarManager,
    private val isPreview: () -> Boolean,
) : ActivityTabWebContentsDelegateAndroid(
    tab, activity, activity, false, activity.chromeControls, activity.fullscreenManager, creators,
    activity.tabModelSelectorSupplier, activity.compositorViewHolderSupplier, activity.modalDialogManagerSupplier, snackbars, access,
) {
    override fun shouldCreateWebContents(targetUrl: GURL) = !isPreview() && super.shouldCreateWebContents(targetUrl)

    override fun canDownload(url: GURL, requestMethod: String) = !isPreview() && super.canDownload(url, requestMethod)

    override fun canEnterFullscreenModeForTab(frame: RenderFrameHost) = !isPreview() && super.canEnterFullscreenModeForTab(frame)

    /**
     * Fullscreen asks for the window first. The small window's video goes fullscreen to fill it, and the window must not
     * grow back for that: Android 16 lets it.
     */
    override fun activateContents() {
        if (!activity.isInPictureInPictureMode) super.activateContents()
    }

    /** A site shows its page from a notification. Chrome would go through the browser's window, also for another one's page. */
    override fun bringActivityToForeground() {
        activity.getSystemService(ActivityManager::class.java).moveTaskToFront(activity.taskId, 0)
    }

    override fun getDisplayMode() = when (activity.pageDisplay) {
        PageDisplay.BROWSER -> super.getDisplayMode()
        PageDisplay.STANDALONE -> DisplayMode.STANDALONE
        PageDisplay.FULLSCREEN -> DisplayMode.FULLSCREEN
    }

    override fun getBottomControlsHeight() = if (isPreview()) 0 else super.getBottomControlsHeight()

    override fun getBottomControlsMinHeight() = if (isPreview()) 0 else super.getBottomControlsMinHeight()
}

/** Sends a page's addresses for other apps through the browser's question, and private sites to a private tab. */
internal class ChromiumNavigationHandler(
    delegate: ExternalNavigationDelegate,
    private val page: () -> ChromiumPage?,
    private val preview: () -> ChromiumLinkPreview?,
) : ExternalNavigationHandler(delegate) {
    override fun shouldOverrideUrlLoading(params: ExternalNavigationParams): OverrideUrlLoadingResult {
        val url = params.url.spec
        val transition = params.pageTransition
        val page = page()
        if (params.isMainFrame) {
            val isHistory = transition and PageTransition.FORWARD_BACK != 0
            page?.links?.onNavigation(params.isRendererInitiated, params.hasUserGesture(), params.isRedirect, isHistory)
        }
        val isForm = transition and PageTransition.CORE_MASK == PageTransition.FORM_SUBMIT && !params.isRedirect
        val navigation = page?.navigation(url, params.isMainFrame, params.hasUserGesture(), params.isRendererInitiated, isForm)
            ?: if (preview()?.refusesNavigation(url) == true) Navigation.STAYS else Navigation.LOADS
        return when (navigation) {
            Navigation.LOADS -> OverrideUrlLoadingResult.forNoOverride()
            // Chromium closes the tab after "external intent" when the person has not gone anywhere in it yet, or takes it
            // back to the page before. A frame inside the page has no such tab of its own.
            Navigation.STAYS if params.isMainFrame -> OverrideUrlLoadingResult.forAsyncAction()
            else -> OverrideUrlLoadingResult.forExternalIntent()
        }
    }
}

/** Tells the browser what a long press hit; an empty menu keeps Chrome from showing its own. */
internal class LongPressReporter(private val page: () -> ChromiumPage?) : ContextMenuPopulatorFactory {
    override fun createContextMenuPopulator(
        context: Context,
        params: ContextMenuParams,
        nativeDelegate: ContextMenuNativeDelegate?,
    ): ContextMenuPopulator = object : ContextMenuPopulator {
        override fun buildContextMenu(): List<ModelList> {
            page()?.onLongPress(params)
            return emptyList()
        }

        override fun onItemSelected(itemId: Int) = false

        override fun onMenuClosed() = Unit

        override fun isIncognito() = page()?.isPrivate == true

        override fun getPageTitle() = ""

        override fun getChipDelegate(): ChipDelegate? = null
    }

    override fun onDestroy() = Unit
}
