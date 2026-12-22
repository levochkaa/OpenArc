package com.levochkaa.openarc.engine.chromium

import android.app.Activity
import android.content.Context
import org.chromium.base.supplier.MonotonicObservableSupplier
import org.chromium.base.supplier.OneshotSupplier
import org.chromium.cc.input.BrowserControlsState
import org.chromium.chrome.browser.app.tabmodel.AsyncTabParamsManagerSingleton
import org.chromium.chrome.browser.app.tabmodel.TabModelOrchestrator
import org.chromium.chrome.browser.app.tabwindow.TabWindowManagerSingleton
import org.chromium.chrome.browser.externalnav.ExternalNavigationDelegateImpl
import org.chromium.chrome.browser.flags.ActivityType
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
import org.chromium.ui.modelutil.MVCListAdapter.ModelList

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
    override fun createWebContentsDelegate(tab: Tab) = activity.createDelegate(tab)

    override fun createExternalNavigationHandler(tab: Tab): ExternalNavigationHandler =
        ChromiumNavigationHandler(ExternalNavigationDelegateImpl(tab)) { pages.page(tab) }

    override fun createContextMenuPopulatorFactory(tab: Tab): ContextMenuPopulatorFactory =
        LongPressReporter { pages.page(tab) }

    /** The browser's bars are not Chrome's, so none of Chrome's bars ever shows. */
    override fun createBrowserControlsVisibilityDelegate(tab: Tab): BrowserControlsVisibilityDelegate =
        BrowserControlsVisibilityDelegate(BrowserControlsState.BOTH)

    override fun createNativePage(url: String, candidatePage: NativePage?, tab: Tab, pdfInfo: PdfInfo?): NativePage? = null

    override fun getTabModelType() = TabModelType.STANDARD

    override fun isCustomTab() = false

    override fun isTabInPwa() = false

    override fun isTabInBrowser() = true

    override fun isTabInPopup() = false
}

/** Sends a page's addresses for other apps through the browser's question, and private sites to a private tab. */
internal class ChromiumNavigationHandler(delegate: ExternalNavigationDelegate, private val page: () -> ChromiumPage?) :
    ExternalNavigationHandler(delegate) {
    override fun shouldOverrideUrlLoading(params: ExternalNavigationParams): OverrideUrlLoadingResult {
        val isTaken = page()
            ?.takesNavigation(params.url.spec, params.isMainFrame, params.hasUserGesture(), params.isRendererInitiated) == true
        return if (isTaken) OverrideUrlLoadingResult.forExternalIntent() else OverrideUrlLoadingResult.forNoOverride()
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
