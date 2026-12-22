package com.levochkaa.openarc.engine.chromium

import org.chromium.chrome.browser.ui.browser_window.ChromeAndroidTask
import org.chromium.base.supplier.OneshotSupplier
import android.graphics.Color
import org.chromium.base.supplier.MonotonicObservableSupplier
import org.chromium.base.supplier.NullableObservableSupplier
import org.chromium.base.supplier.ObservableSuppliers
import org.chromium.base.supplier.OneshotSupplierImpl
import org.chromium.base.supplier.SettableMonotonicObservableSupplier
import org.chromium.chrome.browser.back_press.BackPressManager
import org.chromium.chrome.browser.bookmarks.BookmarkModel
import org.chromium.chrome.browser.bookmarks.TabBookmarker
import org.chromium.chrome.browser.profiles.Profile
import org.chromium.chrome.browser.ui.RootUiCoordinator
import org.chromium.chrome.browser.ui.edge_to_edge.EdgeToEdgeController
import org.chromium.chrome.browser.ui.edge_to_edge.NoOpTopInsetProvider

/** What Chrome puts around a page, without its toolbar: sheets, messages, selection and page zoom stay. */
internal fun ChromiumActivity.createChromiumRootUi(
    profileSupplier: MonotonicObservableSupplier<Profile>,
    bookmarkModelSupplier: NullableObservableSupplier<BookmarkModel>,
    tabBookmarkerSupplier: MonotonicObservableSupplier<TabBookmarker>,
    edgeToEdgeControllerSupplier: SettableMonotonicObservableSupplier<EdgeToEdgeController>,
    chromeAndroidTaskSupplier: OneshotSupplier<ChromeAndroidTask>,
    backPressManager: BackPressManager,
): RootUiCoordinator = object : RootUiCoordinator(
    this,
    null,
    shareDelegateSupplier,
    activityTabProvider,
    profileSupplier,
    bookmarkModelSupplier,
    tabBookmarkerSupplier,
    tabModelSelectorSupplier,
    OneshotSupplierImpl(),
    OneshotSupplierImpl(),
    OneshotSupplierImpl(),
    OneshotSupplierImpl(),
    chromeControls,
    windowAndroid,
    activityResultTracker,
    chromeAndroidTaskSupplier,
    lifecycleDispatcher,
    multiWindowModeStateDispatcher,
    layoutManagerSupplier,
    this,
    { activityThemeColor },
    modalDialogManagerSupplier.asNonNull(),
    this,
    { supportsAppMenu() },
    tabCreatorManagerSupplier,
    fullscreenManager,
    compositorViewHolderSupplier,
    tabContentManagerSupplier,
    snackbarManagerSupplier,
    edgeToEdgeControllerSupplier,
    NoOpTopInsetProvider(),
    activityType,
    { isInOverviewMode },
    this,
    this,
    intentRequestTracker,
    ephemeralTabCoordinatorSupplier,
    false,
    backPressManager,
    savedInstanceState,
    persistentInstanceState,
    ObservableSuppliers.createNonNull(Color.TRANSPARENT),
    checkNotNull(edgeToEdgeManager),
    ObservableSuppliers.alwaysFalse(),
    null,
    null,
) {
    override fun initializeToolbar() = Unit

    override fun getControlContainerHeightResource() = R.dimen.no_toolbar_height

    override fun isContextualSearchEnabled() = false

    /** The browser colors the system's bars itself. */
    override fun shouldAllowThemingInNightMode() = true

    override fun shouldAllowBrightThemeColors() = true
}
